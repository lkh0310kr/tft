use super::*;

impl Render for WebWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(debug_assertions)]
        self.publish_web_debug(cx);
        if let Some((group_id, path)) = self.pending_radial_open.take() {
            if self.model.group(group_id).is_some() {
                self.activate_group(group_id, cx);
                if let Ok(node) = self.vault.lookup(&path) {
                    self.open(node, path, false, window, cx);
                }
            }
        }
        if self.pending_quick_switcher_focus_restore {
            self.pending_quick_switcher_focus_restore = false;
            self.focus_editor(window, cx);
        }
        if let Some((node, path)) = self.pending_quick_switcher_open.take() {
            self.open(node, path, false, window, cx);
        }
        if let Some((index, offset)) = self.pending_search_open.take() {
            if let Some(hit) = self.search_hits.get(index) {
                self.open(hit.node, hit.path.clone(), false, window, cx);
                if let Some(offset) = offset {
                    self.active_editor().update(cx, |editor, cx| {
                        editor.reveal_offset(offset, cx);
                    });
                }
            }
        }
        if let Some((target, new_tab)) = self.pending_link.take() {
            let source = self.pending_link_source.take();
            self.follow_link_target(target, new_tab, source, window, cx);
        }
        let theme = cx.global::<Theme>().clone();
        let tokens = &theme.tokens;
        let quick_switcher_results = self.quick_switcher_results(cx);
        let quick_switcher_input = self.quick_switcher_input.clone();
        let mod_key = tft_drive_web::modifier_key_label();
        let (active_node_before_close, active_is_canvas) = self
            .model
            .active()
            .and_then(|group| group.active())
            .map(|tab| (tab.node, tab.path.as_deref()))
            .map(|(node, path)| {
                (
                    node,
                    path.is_some_and(|path| {
                        tft_formats::FileKind::from_path(path) == tft_formats::FileKind::Canvas
                    }),
                )
            })
            .unwrap_or((None, false));
        if self.canvas_card_editor.as_ref().is_some_and(|editor| {
            Some(editor.file) != active_node_before_close || !active_is_canvas
        }) {
            self.close_canvas_card_editor(window, cx);
        }
        // Desktop has one Files pane in the left dock; Search is a main-area
        // tab, not a dock tab. Keeping the dock on Files is the shell parity.
        if self.model.dock.tab != LeftTab::Files {
            self.model.dock.select(LeftTab::Files);
        }
        let active_tab = self.model.active().and_then(|group| group.active());
        let active_node = active_tab.and_then(|tab| tab.node);
        let active_index = self.model.active().map_or(0, |group| group.active_tab);
        let tab_count = self.model.active().map_or(0, |group| group.tabs.len());
        let active_group_id = self.model.active_group;
        let tab_drop_boundary = self.tab_drop_boundary;
        let can_back = active_tab.is_some_and(|tab| tab.history_ix > 1);
        let can_forward = active_tab.is_some_and(|tab| tab.history_ix < tab.history.len());
        let rows = self
            .tree
            .rows()
            .map(|row| {
                (
                    row.node,
                    row.key.clone(),
                    row.path.clone(),
                    row.name.clone(),
                    row.tag.clone(),
                    row.depth,
                    row.is_folder,
                    row.node.is_some() && row.node == active_node,
                    self.tree_selection.contains(&row.path),
                    self.tree_focused_key.as_deref() == Some(row.key.as_str()),
                    self.tree.is_collapsed_key(&row.key),
                )
            })
            .collect::<Vec<_>>();
        let tabs = self
            .model
            .active()
            .into_iter()
            .flat_map(|group| group.tabs.iter())
            .enumerate()
            .map(|(index, tab)| {
                let title = tft_app::workspace::workspace_leaf_title(tab.path.as_deref(), tab.mode);
                let active = index == active_index;
                let divider = !active && index + 1 != active_index && index + 1 != tab_count;
                (
                    index,
                    tab.path.clone().unwrap_or_default(),
                    title,
                    tab.pinned,
                    active,
                    divider,
                )
            })
            .collect::<Vec<_>>();
        let active_mode = active_tab.map_or(ViewMode::default_editing(), |tab| tab.mode);
        let active_document_is_markdown =
            self.is_markdown_node(active_tab.and_then(|tab| tab.node));
        let radial_tree_active = self.radial_tree_active.contains(&active_group_id);
        let main_content = self.render_layout_content(
            &self.model.layout.clone(),
            &mut Vec::new(),
            &mod_key,
            &theme,
            cx,
        );
        let mode_icon = tft_app::ui::workspace_document_mode_icon(active_mode);
        let active_title = tft_app::workspace::workspace_leaf_title(
            active_tab.and_then(|tab| tab.path.as_deref()),
            active_tab.map_or(ViewMode::default_editing(), |tab| tab.mode),
        );
        let breadcrumbs = tft_app::workspace::workspace_breadcrumbs(
            active_tab.and_then(|tab| tab.path.as_deref()),
        );
        let breadcrumb = tft_app::ui::workspace_breadcrumb_trail(
            breadcrumbs
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, (label, path))| {
                    tft_app::ui::workspace_breadcrumb_item(
                        ("web-document-folder-crumb", index),
                        label,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tree.reveal(&path);
                        this.model.dock.show(LeftTab::Files);
                        this.set_left_dock_visible(true, cx);
                    }))
                    .into_any_element()
                })
                .collect::<Vec<_>>(),
            &theme,
        );
        let preview_workspace = cx.entity().downgrade();
        let loading_folders = self.loading_folders.clone();
        let files_content = {
            div()
                .id("web-files-scroll")
                .key_context("WebExplorer")
                .track_focus(&self.tree_focus)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                    this.handle_tree_key(event, window, cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|this, event: &MouseDownEvent, window, cx| {
                        window.focus(&this.tree_focus, cx);
                        this.file_tree_context_menu = Some(FileTreeContextMenu {
                            position: event.position,
                            node: None,
                            key: String::new(),
                            path: String::new(),
                            is_folder: false,
                        });
                        cx.notify();
                    }),
                )
                .children(rows.into_iter().map(
                    |(
                        node,
                        key,
                        path,
                        name,
                        tag,
                        depth,
                        folder,
                        active,
                        selected,
                        focused,
                        collapsed,
                    )| {
                        let row_path = path.clone();
                        let menu_key = key.clone();
                        let menu_path = path.clone();
                        let menu_node = node;
                        let hover_path = path.clone();
                        let hover_workspace = preview_workspace.clone();
                        let row_element = tft_app::ui::hover_row(
                            tft_app::ui::file_tree_row(
                                SharedString::from(format!("file-{key}")),
                                depth,
                                active,
                                selected,
                                focused,
                                &theme,
                            )
                            .on_click(cx.listener(
                                move |this, event: &gpui::ClickEvent, window, cx| {
                                    this.file_tree_context_menu = None;
                                    let modifiers = event.modifiers();
                                    if let Some(ix) = this.tree.visible_index(&row_path) {
                                        let range = modifiers.shift;
                                        let additive = modifiers.control || modifiers.platform;
                                        this.tree_selection.click(&this.tree, ix, additive, range);
                                        if additive || range {
                                            this.tree_focused_key = Some(key.clone());
                                            window.focus(&this.tree_focus, cx);
                                            cx.notify();
                                            return;
                                        }
                                    }
                                    this.tree_focused_key = Some(key.clone());
                                    if folder {
                                        window.focus(&this.tree_focus, cx);
                                        if let Some(node) = node {
                                            if this.folder_needs_load(node) {
                                                this.tree_focused_key = Some(key.clone());
                                                if this.tree.is_collapsed_key(&key) {
                                                    this.tree.toggle_key(&key);
                                                }
                                                this.request_folder_children(node, &row_path, cx);
                                                cx.notify();
                                                return;
                                            }
                                        }
                                        this.tree.toggle_key(&key);
                                        cx.notify();
                                        this.emit_workspace_state(cx);
                                    } else if let Some(node) = node {
                                        this.open(
                                            node,
                                            row_path.clone(),
                                            modifiers.control || modifiers.platform,
                                            window,
                                            cx,
                                        );
                                    }
                                },
                            ))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    window.focus(&this.tree_focus, cx);
                                    if !this.tree_selection.contains(&menu_path) {
                                        if let Some(index) = this.tree.visible_index(&menu_path) {
                                            this.tree_selection
                                                .click(&this.tree, index, false, false);
                                        }
                                    }
                                    this.file_tree_context_menu = Some(FileTreeContextMenu {
                                        position: event.position,
                                        node: menu_node,
                                        key: menu_key.clone(),
                                        path: menu_path.clone(),
                                        is_folder: folder,
                                    });
                                    cx.notify();
                                }),
                            )
                            .children(tft_app::ui::file_tree_indent_guides(depth, &theme))
                            .child(tft_app::ui::file_tree_row_marker(folder, collapsed, &theme))
                            .child(tft_app::ui::file_tree_row_label().child(name))
                            .children(tag.map(|tag| tft_app::ui::file_tree_row_tag(tag, &theme))),
                            move |over, anchor, modifiers, _window, app| {
                                hover_workspace
                                    .update(app, |this, cx| {
                                        this.file_tree_row_hover(
                                            node,
                                            hover_path.clone(),
                                            over,
                                            anchor,
                                            modifiers,
                                            tft_app::page_preview::Source::Files,
                                            cx,
                                        )
                                    })
                                    .ok();
                            },
                        );
                        let loading =
                            folder && node.is_some_and(|node| loading_folders.contains(&node));
                        div()
                            .relative()
                            .w_full()
                            .when(loading, |wrapper| {
                                let accent = theme.tokens.interactive_accent;
                                wrapper.child(
                                    div()
                                        .absolute()
                                        .top(px(26.))
                                        .left_0()
                                        .right_0()
                                        .h(px(2.))
                                        .overflow_hidden()
                                        .bg(accent.opacity(0.16))
                                        .child(
                                            div()
                                                .h_full()
                                                .w(relative(0.32))
                                                .bg(accent)
                                                .with_animation(
                                                    SharedString::from(format!(
                                                        "folder-loading-{}",
                                                        node.map_or(0, |node| node.0)
                                                    )),
                                                    Animation::new(Duration::from_millis(1100))
                                                        .repeat(),
                                                    |segment, delta| {
                                                        segment.left(relative(delta * 0.68))
                                                    },
                                                ),
                                        ),
                                )
                            })
                            .child(row_element)
                            .into_any_element()
                    },
                ))
                .child(div().flex_1().w_full().min_h(px(0.)).on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.tree_selection.clear();
                        cx.notify();
                    }),
                ))
                .into_any_element()
        };

        let drive_controls = self.drive_controls;
        let file_tree_context_menu = self.file_tree_context_menu.clone().map(|target| {
            let viewport = window.bounds().size;
            let parent = if target.is_folder {
                target.path.clone()
            } else {
                target
                    .path
                    .rsplit_once('/')
                    .map(|(parent, _)| parent.to_owned())
                    .unwrap_or_default()
            };
            let mut menu = tft_app::ui::menu("web-file-tree-context-menu", &theme)
                .absolute()
                .left(
                    target
                        .position
                        .x
                        .min((viewport.width - px(210.)).max(px(0.))),
                )
                .top(
                    target
                        .position
                        .y
                        .min((viewport.height - px(320.)).max(px(0.))),
                )
                .max_h((viewport.height - px(16.)).max(px(0.)))
                .overflow_y_scroll();
            let is_file = !target.is_folder && target.node.is_some();
            // Web has no OS file manager to reveal into, and a row already in the
            // navigation tree has nowhere to be revealed. Leave the row out.
            let menu_rows = tft_app::file_tree_menu::file_tree_menu_items(
                is_file,
                target.is_folder,
                None,
            );
            let drive_id = target
                .node
                .and_then(|node| self.vault.backend(node))
                .and_then(|backend| match backend {
                    BackendObjectId::Drive(id) => Some(id.clone()),
                    BackendObjectId::Local(_) => None,
                });
            let mut children: Vec<gpui::AnyElement> = Vec::new();
            let mut previous_section = None;
            for (index, row) in menu_rows.into_iter().enumerate() {
                // The model keeps two separators above Danger; Obsidian draws one.
                for _ in 0..tft_app::file_tree_menu::separators_above(previous_section, row.section)
                    .min(1)
                {
                    children.push(tft_app::ui::menu_separator(&theme).into_any_element());
                }
                previous_section = Some(row.section);
                let action = row.action;
                let available = match action {
                    tft_app::file_tree_menu::FileTreeMenuAction::NewFile
                    | tft_app::file_tree_menu::FileTreeMenuAction::NewFolder
                    | tft_app::file_tree_menu::FileTreeMenuAction::NewCanvas
                    | tft_app::file_tree_menu::FileTreeMenuAction::SearchInFolder
                    | tft_app::file_tree_menu::FileTreeMenuAction::CopyRelativePath
                    | tft_app::file_tree_menu::FileTreeMenuAction::RevealInSystemExplorer => true,
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenInNewTab => is_file,
                    tft_app::file_tree_menu::FileTreeMenuAction::Duplicate => is_file,
                    tft_app::file_tree_menu::FileTreeMenuAction::Move => is_file,
                    tft_app::file_tree_menu::FileTreeMenuAction::Delete => target.node.is_some(),
                    tft_app::file_tree_menu::FileTreeMenuAction::Rename => is_file,
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenToRight => {
                        is_file && tft_app::workspace::workspace_can_split(self.model.groups.len())
                    }
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenInDefaultApp => {
                        is_file && drive_id.is_some()
                    }
                    _ => false,
                };
                let enabled = row.enabled && available;
                let icon_name = match action {
                    tft_app::file_tree_menu::FileTreeMenuAction::NewFile
                    | tft_app::file_tree_menu::FileTreeMenuAction::OpenInNewTab => "file-plus",
                    tft_app::file_tree_menu::FileTreeMenuAction::NewFolder => "folder-plus",
                    tft_app::file_tree_menu::FileTreeMenuAction::NewCanvas => "layout-dashboard",
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenToRight => {
                        "separator-vertical"
                    }
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenInNewWindow => {
                        "picture-in-picture-2"
                    }
                    tft_app::file_tree_menu::FileTreeMenuAction::Duplicate => "copy",
                    tft_app::file_tree_menu::FileTreeMenuAction::Move => "folder-tree",
                    tft_app::file_tree_menu::FileTreeMenuAction::SearchInFolder => "search",
                    tft_app::file_tree_menu::FileTreeMenuAction::CopyAbsolutePath
                    | tft_app::file_tree_menu::FileTreeMenuAction::CopyRelativePath => "clipboard",
                    tft_app::file_tree_menu::FileTreeMenuAction::OpenInDefaultApp => {
                        "external-link"
                    }
                    tft_app::file_tree_menu::FileTreeMenuAction::RevealInSystemExplorer => {
                        "folder-open"
                    }
                    tft_app::file_tree_menu::FileTreeMenuAction::Rename => "pen-line",
                    tft_app::file_tree_menu::FileTreeMenuAction::Delete => "trash-2",
                };
                let label =
                    if action == tft_app::file_tree_menu::FileTreeMenuAction::OpenInDefaultApp {
                        "Open in Google Drive"
                    } else {
                        row.label
                    };
                let mut item = tft_app::ui::menu_item_with_enabled(
                    "web-file-tree-menu-row",
                    index,
                    Some(icon_name),
                    label,
                    false,
                    enabled,
                    &theme,
                );
                if enabled {
                    item = match action {
                        tft_app::file_tree_menu::FileTreeMenuAction::NewFile => {
                            let parent = parent.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::FileOperationRequested(
                                    FileOperationRequest::CreateNote {
                                        parent: parent.clone(),
                                    },
                                ));
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::NewFolder => {
                            let parent = parent.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::FileOperationRequested(
                                    FileOperationRequest::CreateFolder {
                                        parent: parent.clone(),
                                    },
                                ));
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::NewCanvas => {
                            let parent = parent.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::CreateCanvasRequested {
                                    parent: parent.clone(),
                                });
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::OpenInNewTab => {
                            let node = target.node.expect("enabled file menu row has a node");
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, window, cx| {
                                this.file_tree_context_menu = None;
                                this.open(node, path.clone(), true, window, cx);
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::OpenToRight => {
                            let node = target.node.expect("enabled file menu row has a node");
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, window, cx| {
                                this.file_tree_context_menu = None;
                                this.split_active_group(SplitDirection::Vertical, window, cx);
                                this.open(node, path.clone(), false, window, cx);
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::SearchInFolder => {
                            let search_parent = parent.clone();
                            item.on_click(cx.listener(move |this, _, window, cx| {
                                this.file_tree_context_menu = None;
                                let query = if search_parent.is_empty() {
                                    String::new()
                                } else {
                                    format!("path:\"{search_parent}/\"")
                                };
                                this.show_search(&query, window, cx);
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::CopyRelativePath => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                                this.file_tree_context_menu = None;
                                cx.notify();
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::RevealInSystemExplorer => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                this.tree.reveal(&path);
                                this.tree_focused_key =
                                    this.tree.visible_index(&path).and_then(|index| {
                                        this.tree.row(index).map(|row| row.key.clone())
                                    });
                                this.model.dock.show(LeftTab::Files);
                                this.set_left_dock_visible(true, cx);
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::OpenInDefaultApp => {
                            let drive_id = drive_id.clone().expect("enabled Drive file row");
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                tft_drive_web::open_drive_file(&drive_id);
                                this.file_tree_context_menu = None;
                                cx.notify();
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::Rename => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::RenameFilePromptRequested {
                                    path: path.clone(),
                                });
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::Duplicate => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::DuplicateFileRequested {
                                    path: path.clone(),
                                });
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::Move => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::MoveFilePromptRequested {
                                    path: path.clone(),
                                });
                            }))
                        }
                        tft_app::file_tree_menu::FileTreeMenuAction::Delete => {
                            let path = target.path.clone();
                            item.on_click(cx.listener(move |this, _, _, cx| {
                                this.file_tree_context_menu = None;
                                cx.emit(WebWorkspaceEvent::DeleteFileRequested {
                                    path: path.clone(),
                                });
                            }))
                        }
                        _ => item,
                    };
                }
                children.push(item.into_any_element());
            }
            if target.is_folder {
                let key = target.key.clone();
                let collapsed = self.tree.is_collapsed_key(&key);
                let title = if collapsed {
                    "Expand folder"
                } else {
                    "Collapse folder"
                };
                children.push(tft_app::ui::menu_separator(&theme).into_any_element());
                children.push(
                    tft_app::ui::menu_item(
                        "web-file-tree-menu-toggle-folder",
                        0,
                        Some(if collapsed { "folder-open" } else { "folder" }),
                        title,
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tree.toggle_key(&key);
                        this.file_tree_context_menu = None;
                        cx.notify();
                        this.publish_test_state();
                        this.emit_workspace_state(cx);
                    }))
                    .into_any_element(),
                );
            }
            menu = menu.children(children);
            menu.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        });

        let quick_switcher_overlay = self.quick_switcher_open.then(|| {
            let count = quick_switcher_results.len();
            let panel = tft_app::ui::palette_panel("web-quick-switcher", 620., &theme)
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.quick_switcher_open = false;
                    this.pending_quick_switcher_focus_restore = true;
                    cx.notify();
                }))
                .child(tft_app::ui::palette_search_slot(&theme).child(quick_switcher_input))
                .when(count > 0, |panel| {
                    panel.child(
                        tft_app::ui::palette_results_slot()
                            .id("web-quick-switcher-results")
                            .max_h(px(468.))
                            .overflow_y_scroll()
                            .children(quick_switcher_results.iter().enumerate().map(
                                |(index, hit)| {
                                    let node = hit.node;
                                    let path = hit.path.clone();
                                    let icon_name = match tft_formats::FileKind::from_path(&path) {
                                        tft_formats::FileKind::Canvas => "layout-dashboard",
                                        tft_formats::FileKind::Pdf => "book-open",
                                        _ => "files",
                                    };
                                    let highlights: Vec<_> = hit
                                        .ranges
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
                                    let name =
                                        StyledText::new(SharedString::from(hit.label.clone()))
                                            .with_highlights(highlights);
                                    let detail = if hit.alias {
                                        Some(format!(
                                            "alias of {}",
                                            path.rsplit('/')
                                                .next()
                                                .unwrap_or(&path)
                                                .trim_end_matches(".md")
                                        ))
                                    } else {
                                        path.rsplit_once('/').map(|(parent, _)| parent.to_owned())
                                    };
                                    tft_app::ui::palette_result_row(
                                        SharedString::from(format!("web-quick-switcher-{index}")),
                                        index == self.quick_switcher_selected,
                                        &theme,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.quick_switcher_selected = index;
                                        this.pending_quick_switcher_open =
                                            Some((node, path.clone()));
                                        this.quick_switcher_open = false;
                                        cx.notify();
                                    }))
                                    .child(tft_app::assets::icon(
                                        icon_name,
                                        16.,
                                        theme.tokens.text_muted,
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(14.))
                                            .text_color(if hit.downranked {
                                                theme.tokens.text_muted
                                            } else {
                                                theme.tokens.text_normal
                                            })
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .child(name),
                                    )
                                    .children(detail.map(
                                        |detail| {
                                            div()
                                                .max_w(px(220.))
                                                .flex_shrink_0()
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .text_size(px(11.))
                                                .text_color(theme.tokens.text_muted)
                                                .child(detail)
                                        },
                                    ))
                                },
                            )),
                    )
                })
                .when(count == 0, |panel| {
                    panel.child(
                        tft_app::ui::palette_results_slot().child(
                            div()
                                .h(px(38.))
                                .px(px(10.))
                                .flex()
                                .items_center()
                                .text_size(px(12.))
                                .text_color(theme.tokens.text_muted)
                                .child("No matching files."),
                        ),
                    )
                });
            div()
                .occlude()
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(90.))
                .child(panel)
        });

        let tab_context_menu = self.tab_context_menu.clone().and_then(|target| {
            let group = self.model.group(target.group)?;
            let tab = group.tabs.get(target.index)?;
            let group_id = target.group;
            let index = target.index;
            let total = group.tabs.len();
            let pinned = tab.pinned;
            let path = tab.path.clone();
            let node = tab.node;
            let mode = tab.mode;
            let is_file = node
                .and_then(|node| self.vault.node(node))
                .is_some_and(|node| matches!(&node.kind, NodeKind::File(_)));
            let is_markdown = node
                .and_then(|node| self.vault.node(node))
                .is_some_and(|node| matches!(&node.kind, NodeKind::File(meta) if meta.kind == tft_formats::FileKind::Markdown));
            let is_active = group_id == self.model.active_group && group.active_tab == index;
            let viewport = window.bounds().size;
            let mut menu = tft_app::ui::menu("web-tab-context-menu", &theme)
                .absolute()
                .left(
                    target
                        .position
                        .x
                        .min((viewport.width - px(210.)).max(px(0.))),
                )
                .top(
                    target
                        .position
                        .y
                        .min((viewport.height - px(330.)).max(px(0.))),
                )
                .child(
                    tft_app::ui::menu_item("web-tab-close", 0, Some("x"), "Close", false, &theme)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.tab_context_menu = None;
                            this.activate_group(group_id, cx);
                            this.close_tab(index, window, cx);
                        })),
                );
            if tft_app::tab_close_action_available(
                tft_app::TabCloseAction::Others,
                total,
                index,
            ) {
                menu = menu.child(tft_app::ui::menu_separator(&theme)).child(
                    tft_app::ui::menu_item(
                        "web-tab-close-others",
                        1,
                        Some("x"),
                        "Close others",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.close_tabs_except(
                            |ix, tab| {
                                tft_app::tab_close_action_keeps(
                                    tft_app::TabCloseAction::Others,
                                    ix,
                                    index,
                                    tab,
                                )
                            },
                            window,
                            cx,
                        );
                    })),
                );
                if tft_app::tab_close_action_available(
                    tft_app::TabCloseAction::After,
                    total,
                    index,
                ) {
                    menu = menu.child(
                        tft_app::ui::menu_item(
                            "web-tab-close-after",
                            2,
                            Some("x"),
                            "Close tabs after",
                            false,
                            &theme,
                        )
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.activate_group(group_id, cx);
                                this.close_tabs_except(
                                    |ix, tab| {
                                        tft_app::tab_close_action_keeps(
                                            tft_app::TabCloseAction::After,
                                            ix,
                                            index,
                                            tab,
                                        )
                                    },
                                    window,
                                    cx,
                                );
                            },
                        )),
                    );
                }
                menu = menu.child(
                    tft_app::ui::menu_item(
                        "web-tab-close-all",
                        3,
                        Some("x"),
                        "Close all",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.close_tabs_except(
                            |ix, tab| {
                                tft_app::tab_close_action_keeps(
                                    tft_app::TabCloseAction::All,
                                    ix,
                                    index,
                                    tab,
                                )
                            },
                            window,
                            cx,
                        );
                    })),
                );
            }
            menu = menu
                .child(tft_app::ui::menu_separator(&theme))
                .child(
                    tft_app::ui::menu_item(
                        "web-tab-toggle-pin",
                        4,
                        Some("pin"),
                        if pinned { "Unpin" } else { "Pin" },
                        pinned,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.toggle_tab_pin(index, cx);
                    })),
                )
                .child(tft_app::ui::menu_separator(&theme))
                .child(
                    tft_app::ui::menu_item(
                        "web-tab-duplicate",
                        5,
                        Some("copy"),
                        "Duplicate",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.duplicate_tab(index, window, cx);
                    })),
                );
            if is_active
                && tft_app::workspace::workspace_can_split(self.model.groups.len())
            {
                menu = menu
                    .child(tft_app::ui::menu_separator(&theme))
                    .child(
                        tft_app::ui::menu_item(
                            "web-tab-split-right",
                            6,
                            Some("separator-vertical"),
                            "Split right",
                            false,
                            &theme,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.tab_context_menu = None;
                            this.activate_group(group_id, cx);
                            this.activate_tab(index, window, cx);
                            this.split_active_group(SplitDirection::Vertical, window, cx);
                        })),
                    )
                    .child(
                        tft_app::ui::menu_item(
                            "web-tab-split-down",
                            7,
                            Some("separator-horizontal"),
                            "Split down",
                            false,
                            &theme,
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.tab_context_menu = None;
                            this.activate_group(group_id, cx);
                            this.activate_tab(index, window, cx);
                            this.split_active_group(SplitDirection::Horizontal, window, cx);
                        })),
                    );
            }
            if is_active && is_file {
                menu = menu.child(tft_app::ui::menu_separator(&theme)).child(
                    tft_app::ui::menu_item(
                        "web-tab-rename",
                        11,
                        Some("pen-line"),
                        "Rename...",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.activate_tab(index, window, cx);
                        this.edit_active_title(window, cx);
                    })),
                );
                let move_path = path.clone().unwrap_or_default();
                menu = menu.child(
                    tft_app::ui::menu_item(
                        "web-tab-move-file",
                        15,
                        Some("folder-tree"),
                        "Move file to...",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.activate_tab(index, window, cx);
                        cx.emit(WebWorkspaceEvent::MoveFilePromptRequested {
                            path: move_path.clone(),
                        });
                    })),
                );
                if is_markdown && mode.is_editing() {
                    menu = menu
                        .child(
                            tft_app::ui::menu_item(
                                "web-tab-find",
                                12,
                                Some("search"),
                                "Find...",
                                false,
                                &theme,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.activate_group(group_id, cx);
                                this.activate_tab(index, window, cx);
                                this.active_editor().update(cx, |editor, cx| {
                                    editor.open_find("", false, window, cx)
                                });
                            })),
                        )
                        .child(
                            tft_app::ui::menu_item(
                                "web-tab-replace",
                                13,
                                Some("search"),
                                "Replace...",
                                false,
                                &theme,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.activate_group(group_id, cx);
                                this.activate_tab(index, window, cx);
                                this.active_editor().update(cx, |editor, cx| {
                                    editor.open_find("", true, window, cx)
                                });
                            })),
                        )
                        .child(
                            tft_app::ui::menu_item(
                                "web-tab-add-property",
                                14,
                                Some("circle-plus"),
                                "Add file property",
                                false,
                                &theme,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.tab_context_menu = None;
                                this.activate_group(group_id, cx);
                                this.activate_tab(index, window, cx);
                                this.run_metadata_command(
                                    "markdown:add-metadata-property",
                                    window,
                                    cx,
                                );
                            })),
                        );
                }
            }
            if let Some(path) = path {
                let reveal_path = path.clone();
                menu = menu.child(
                    tft_app::ui::menu_item(
                        "web-tab-reveal",
                        9,
                        Some("folder-open"),
                        "Reveal in navigation",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.tree.reveal(&reveal_path);
                        this.tree_focused_key = this
                            .tree
                            .visible_index(&reveal_path)
                            .and_then(|index| this.tree.row(index).map(|row| row.key.clone()));
                        this.model.dock.show(LeftTab::Files);
                        this.set_left_dock_visible(true, cx);
                    })),
                );
                if let Some(node) = node {
                    menu = menu.child(
                        tft_app::ui::menu_item(
                            "web-tab-open-drive",
                            8,
                            Some("arrow-up-right"),
                            "Open in Google Drive",
                            false,
                            &theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(BackendObjectId::Drive(id)) = this.vault.backend(node) {
                                tft_drive_web::open_drive_file(id);
                            }
                            this.tab_context_menu = None;
                            cx.notify();
                        })),
                    );
                }
                let delete_path = path.clone();
                menu = menu.child(
                    tft_app::ui::menu_item(
                        "web-tab-copy-path",
                        10,
                        Some("clipboard"),
                        "Copy path",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_group(group_id, cx);
                        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                        this.tab_context_menu = None;
                        cx.notify();
                    })),
                );
                menu = menu.child(
                    tft_app::ui::menu_item(
                        "web-tab-delete-file",
                        16,
                        Some("trash-2"),
                        "Delete file",
                        false,
                        &theme,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.tab_context_menu = None;
                        this.activate_group(group_id, cx);
                        this.activate_tab(index, window, cx);
                        cx.emit(WebWorkspaceEvent::DeleteFileRequested {
                            path: delete_path.clone(),
                        });
                    })),
                );
            }
            Some(menu.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()))
        });

        let editor_context_menu = self.render_editor_context_menu(&theme, window, cx);

        let preview_overlays =
            self.file_previews
                .iter()
                .enumerate()
                .filter_map(|(depth, preview)| {
                    preview.as_ref().map(|preview| {
                        let preview = preview.clone();
                        let reader = self.file_preview_views[depth].clone();
                        let viewport = window.bounds().size;
                        let anchor_right =
                            preview.anchor.origin.x.as_f32() + preview.anchor.size.width.as_f32();
                        let left = if anchor_right + 462.0 <= viewport.width.as_f32() {
                            anchor_right + 10.0
                        } else {
                            (preview.anchor.origin.x.as_f32() - 462.0).max(0.0)
                        };
                        let top = (preview.anchor.origin.y.as_f32()
                            + preview.anchor.size.height.as_f32()
                            + 10.0)
                            .min((viewport.height.as_f32() - 402.0).max(0.0));
                        let workspace = cx.entity().downgrade();
                        let editing = self
                            .preview_editors
                            .get(&depth)
                            .map(|preview| preview.editor.clone());
                        let mut overlay = div()
                            .id(SharedString::from(format!(
                                "web-file-hover-preview-{depth}"
                            )))
                            .absolute()
                            .left(px(left))
                            .top(px(top))
                            .w(px(450.))
                            .h(px(400.))
                            .overflow_hidden()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_primary)
                            .shadow_lg()
                            .on_hover(move |over, _, app| {
                                workspace
                                    .update(app, |this, cx| {
                                        this.file_preview_popup_hover(depth, *over, cx)
                                    })
                                    .ok();
                            });
                        if let Some(editor) = editing {
                            let escape_workspace = cx.entity().downgrade();
                            overlay = overlay.child(editor).capture_key_down(
                                move |event, window, app| {
                                    if event.keystroke.key == "escape" {
                                        app.stop_propagation();
                                        escape_workspace
                                            .update(app, |this, cx| {
                                                this.close_file_preview_from(depth, cx);
                                                let focus = this
                                                    .active_editor()
                                                    .read(cx)
                                                    .focus_handle_ref()
                                                    .clone();
                                                window.focus(&focus, cx);
                                            })
                                            .ok();
                                    }
                                },
                            );
                            let outside_workspace = cx.entity().downgrade();
                            overlay = overlay.on_mouse_down_out(move |_, _, app| {
                                outside_workspace
                                    .update(app, |this, cx| this.close_file_preview_from(depth, cx))
                                    .ok();
                            });
                        } else {
                            let workspace = cx.entity().downgrade();
                            overlay = overlay
                                .on_click(move |event, window, app| {
                                    workspace
                                        .update(app, |this, cx| {
                                            let on_link = this
                                                .hovered_preview_link
                                                .as_ref()
                                                .is_some_and(|(_, _, _, target_depth)| {
                                                    *target_depth == depth + 1
                                                });
                                            if !on_link {
                                                this.edit_file_preview(
                                                    depth,
                                                    event.position(),
                                                    window,
                                                    cx,
                                                );
                                            }
                                        })
                                        .ok();
                                })
                                .child(reader);
                        }
                        overlay
                    })
                })
                .collect::<Vec<_>>();

        let narrow_viewport = f32::from(window.bounds().size.width) < 510.;
        self.narrow_viewport = narrow_viewport;
        let dock_header = tft_app::ui::workspace_dock_header(&theme)
            .gap(px(3.))
            .px_2()
            .child(div().flex_1())
            .child(
                tft_app::ui::icon_button("web-sidebar-toggle", "panel-left", &theme)
                    .opacity(0.72)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if narrow_viewport {
                            this.narrow_dock_open = false;
                        }
                        this.set_left_dock_visible(false, cx);
                    })),
            );
        let dock_panel = div().flex().flex_col().size_full().child(files_content);
        let vault_popover = self.render_vault_popover(&theme, cx);
        let dock_footer = tft_app::ui::workspace_dock_footer(&theme).child(
            tft_app::ui::workspace_dock_profile_button(
                "web-vault-switcher",
                self.vault_name.clone(),
                &theme,
            )
            .when(self.vault_menu_open, |button| {
                button.bg(theme.tokens.background_modifier_hover)
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.vault_menu_open = !this.vault_menu_open;
                cx.notify();
            }))
            // Keep the menu's anchor on the footer row, as Desktop does.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_0()
                    .children(vault_popover),
            ),
        );
        let dock_resize_handle = tft_app::ui::workspace_dock_resize_handle(
            "web-left-dock-resize",
            true,
            self.dock_dragging,
            &theme,
        )
        .on_drag(DockResizeDrag, |_, _, _, cx| cx.new(|_| EmptyDragPreview));

        let viewport_width = f32::from(window.bounds().size.width);
        let dock_width =
            tft_app::ui::workspace_dock_width_for_viewport(self.dock_width, viewport_width);
        let dock_visible = self.model.dock.visible
            && (dock_width.is_some() || (narrow_viewport && self.narrow_dock_open));
        let dock_width = if narrow_viewport {
            if self.narrow_dock_open {
                (viewport_width - 140.).clamp(150., 300.)
            } else {
                0.
            }
        } else {
            dock_width.unwrap_or(0.)
        };
        div()
            .size_full()
            .relative()
            .key_context("Workspace")
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, _, cx| {
                    this.file_preview_modifiers_changed(event.modifiers, cx)
                },
            ))
            .on_action(cx.listener(|this, action: &RunWebCommand, window, cx| {
                this.last_web_action = action.id.clone();
                if action.binding.as_deref().is_some_and(|binding| {
                    !this.hotkey_is_active(&action.id, binding)
                }) {
                    return;
                }
                match action.id.as_str() {
                    "web:toggle-dock" => this.toggle_left_dock(cx),
                    "web:reload" => {
                        let _ = js_sys::eval("window.location.reload()");
                    }
                    "switcher:open" => this.open_quick_switcher(window, cx),
                    "command-palette:open" => this.open_command_palette(window, cx),
                    "workspace:new-tab" => this.new_tab(cx),
                    "workspace:close" => {
                        let index = this.model.active().map(|group| group.active_tab);
                        if let Some(index) = index {
                            let pinned = this.model.active()
                                .and_then(|group| group.tabs.get(index))
                                .is_some_and(|tab| tab.pinned);
                            if pinned {
                                this.toggle_tab_pin(index, cx);
                            } else {
                                this.close_tab(index, window, cx);
                            }
                        }
                    }
                    "workspace:close-others" | "workspace:close-others-tab-group" => {
                        let active_index = this.model.active().map(|group| group.active_tab);
                        this.close_tabs_except(
                            |index, tab| Some(index) == active_index || tab.pinned,
                            window,
                            cx,
                        );
                    }
                    "workspace:copy-path" => {
                        if let Some(path) = this.current_path().map(str::to_owned) {
                            cx.write_to_clipboard(ClipboardItem::new_string(path));
                            cx.notify();
                        }
                    }
                    "canvas:new-file" => {
                        cx.emit(WebWorkspaceEvent::CreateCanvasRequested {
                            parent: String::new(),
                        });
                    }
                    "app:switch-vault" => {
                        cx.emit(WebWorkspaceEvent::SwitchVaultRequested);
                    }
                    "file-explorer:move-file" => {
                        if let Some(path) = this.current_path().map(str::to_owned) {
                            cx.emit(WebWorkspaceEvent::MoveFilePromptRequested { path });
                        }
                    }
                    "editor:context-menu" => {
                        if this.can_edit_active_markdown() {
                            this.active_editor()
                                .update(cx, |editor, cx| editor.context_menu_at_caret(cx));
                        }
                    }
                    "editor:focus" => this.focus_editor(window, cx),
                    "open-with-default-app:open" | "open-with-default-app:show" => {
                        if let Some(id) = this.active_drive_id() {
                            tft_drive_web::open_drive_file(&id);
                        }
                    }
                    "workspace:toggle-pin" => {
                        let index = this.model.active().map(|group| group.active_tab);
                        if let Some(index) = index {
                            this.toggle_tab_pin(index, cx);
                        }
                    }
                    "workspace:split-vertical" => this.split_active_group(
                        SplitDirection::Vertical,
                        window,
                        cx,
                    ),
                    "workspace:split-horizontal" => this.split_active_group(
                        SplitDirection::Horizontal,
                        window,
                        cx,
                    ),
                    "workspace:close-tab-group" => this.close_active_group(window, cx),
                    "workspace:next-tab" | "workspace:previous-tab" => {
                        let next = this.model.active().and_then(|group| {
                            tft_app::cycle_tab_index(
                                group.active_tab,
                                group.tabs.len(),
                                action.id == "workspace:next-tab",
                            )
                        });
                        if let Some(index) = next {
                            this.activate_tab(index, window, cx);
                        }
                    }
                    id if id.starts_with("workspace:goto-tab-")
                        || id == "workspace:goto-last-tab" =>
                    {
                        let count = this.model.active().map_or(0, |group| group.tabs.len());
                        let index = if id == "workspace:goto-last-tab" {
                            count.checked_sub(1)
                        } else {
                            id.rsplit('-')
                                .next()
                                .and_then(|number| number.parse::<usize>().ok())
                                .and_then(|number| number.checked_sub(1))
                                .filter(|index| *index < count)
                        };
                        if let Some(index) = index {
                            this.activate_tab(index, window, cx);
                        }
                    }
                    "global-search:open" => {
                        let query = this.search_input.read(cx).text().to_owned();
                        this.show_search(&query, window, cx);
                    }
                    "app:go-back" => this.navigate_history(false, window, cx),
                    "app:go-forward" => this.navigate_history(true, window, cx),
                    "markdown:toggle-preview" => this.toggle_view(window, cx),
                    "editor:toggle-source" => this.toggle_source_view(window, cx),
                    "workspace:edit-file-title" => this.edit_active_title(window, cx),
                    "editor:rename-heading" => this.request_rename_heading(cx),
                    "editor:focus-left" => {
                        this.focus_neighbor(SplitDirection::Vertical, false, window, cx)
                    }
                    "editor:focus-right" => {
                        this.focus_neighbor(SplitDirection::Vertical, true, window, cx)
                    }
                    "editor:focus-top" => {
                        this.focus_neighbor(SplitDirection::Horizontal, false, window, cx)
                    }
                    "editor:focus-bottom" => {
                        this.focus_neighbor(SplitDirection::Horizontal, true, window, cx)
                    }
                    "markdown:add-metadata-property"
                    | "markdown:add-alias"
                    | "markdown:clear-metadata-properties"
                    | "editor:toggle-fold-properties" => {
                        this.run_metadata_command(&action.id, window, cx)
                    }
                    id if tft_app::text::table::TableCommand::from_id(id).is_some() => {
                        this.run_table_command(id, window, cx)
                    }
                    "graph:open" => {
                        this.toggle_graph_view(this.model.active_group, window, cx)
                    }
                    "graph:open-local" => {
                        this.open_local_graph(this.model.active_group, window, cx)
                    }
                    "editor:save-file" => cx.emit(WebWorkspaceEvent::SaveRequested),
                    "editor:open-search" => this
                        .active_editor()
                        .update(cx, |editor, cx| editor.open_find("", false, window, cx)),
                    "editor:open-search-replace" => this
                        .active_editor()
                        .update(cx, |editor, cx| editor.open_find("", true, window, cx)),
                    id if Self::is_markdown_editor_command(id) => {
                        this.run_markdown_editor_command(id, window, cx)
                    }
                    "editor:follow-link" => this.follow_editor_link(false, false, window, cx),
                    "editor:open-link-in-new-leaf" => {
                        this.follow_editor_link(true, false, window, cx)
                    }
                    "editor:open-link-in-new-split" => {
                        this.follow_editor_link(false, true, window, cx)
                    }
                    "file-explorer:open" => this.open_file_explorer(false, window, cx),
                    "file-explorer:reveal-active-file" => {
                        this.open_file_explorer(true, window, cx)
                    }
                    "file-explorer:new-file" => this.request_new_note(cx),
                    "file-explorer:new-folder" => {
                        cx.emit(WebWorkspaceEvent::FileOperationRequested(
                            FileOperationRequest::CreateFolder {
                                parent: String::new(),
                            },
                        ));
                    }
                    "file-explorer:duplicate-file" => {
                        if let Some(path) = this.current_path().map(str::to_owned) {
                            cx.emit(WebWorkspaceEvent::DuplicateFileRequested { path });
                        }
                    }
                    "app:delete-file" => {
                        if let Some(path) = this.current_path().map(str::to_owned) {
                            cx.emit(WebWorkspaceEvent::DeleteFileRequested { path });
                        }
                    }
                    "app:toggle-left-sidebar" => this.toggle_left_dock(cx),
                    _ => {}
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.file_tree_context_menu.take().is_some()
                        || this.tab_context_menu.take().is_some()
                    {
                        cx.notify();
                    }
                }),
                                )
            .flex()
            .flex_col()
            .bg(tokens.background_primary)
            .text_color(tokens.text_normal)
            .font_family(theme.ui_font.clone())
                                .child(
                                    div()
                    .flex_1()
                    .min_h_0()
                    .relative()
                                        .flex()
                    .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DockResizeDrag>, _, cx| {
                        this.dock_width = tft_app::ui::workspace_dock_width_at(
                            f32::from(event.event.position.x),
                            f32::from(event.bounds.origin.x),
                            f32::from(event.bounds.size.width),
                        );
                        this.dock_dragging = true;
                        cx.notify();
                    }))
                    .on_drop(cx.listener(|this, _: &DockResizeDrag, _, cx| {
                        this.dock_dragging = false;
                        this.emit_workspace_state(cx);
                        cx.notify();
                    }))
                    .when(dock_visible, |layout| {
                        let dock = tft_app::ui::workspace_dock_shell(
                            px(dock_width),
                            dock_header,
                            dock_panel,
                            dock_footer,
                            dock_resize_handle,
                            &theme,
                        )
                        .border_r_1()
                        .border_color(tokens.tab_outline_color);
                        if narrow_viewport {
                            // A phone-width viewport has no room for a dock
                            // beside the editor: the dock becomes a drawer
                            // over it. `deferred` keeps both the scrim and the
                            // drawer above the editor, which is added after
                            // this child in the tree.
                            layout
                                .child(gpui::deferred(
                                    div()
                                        .absolute()
                                        .inset_0()
                                        .occlude()
                                        .bg(gpui::hsla(0., 0., 0., 0.35))
                                        // Close on the release: on the press, the
                                        // editor underneath would take the
                                        // following release as a caret click.
                                        .on_mouse_up(
                                            MouseButton::Left,
                                            cx.listener(|this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.narrow_dock_open = false;
                                                this.set_left_dock_visible(false, cx);
                                            }),
                                        ),
                                ))
                                .child(gpui::deferred(
                                    dock.absolute()
                                        .top_0()
                                        .left_0()
                                        .h_full()
                                        .occlude()
                                        .shadow_lg(),
                                ))
                        } else {
                            layout.child(dock)
                        }
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .when(self.model.groups.len() == 1, |area| area.child(
                                tft_app::ui::workspace_tab_strip_shell(&theme)
                                    .flex_shrink_0()
                                    .when(!dock_visible, |strip| {
                                        strip.child(
                                            div()
                                                .h_full()
                                                .flex()
                                                .items_center()
                                                .child(
                                                    tft_app::ui::icon_button(
                                                        "web-sidebar-restore",
                                                        "panel-left",
                                                        &theme,
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, _, _, cx| {
                                                            if narrow_viewport {
                                                                this.narrow_dock_open = true;
                                                            }
                                                            this.set_left_dock_visible(true, cx);
                                                        },
                                                    )),
                                                ),
                                        )
                                    })
                                    .child(tft_app::ui::workspace_tab_strip_navigation(
                                        tft_app::ui::icon_button(
                                            "web-tab-back",
                                            "arrow-left",
                                            &theme,
                                        )
                                        .when(!can_back, |button| button.opacity(0.4))
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.navigate_history(false, window, cx)
                                            }),
                                        ),
                                        tft_app::ui::icon_button(
                                            "web-tab-forward",
                                            "arrow-right",
                                            &theme,
                                        )
                                        .when(!can_forward, |button| button.opacity(0.4))
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.navigate_history(true, window, cx)
                                            }),
                                        ),
                                        &theme,
                                    ))
                                    .child(tft_app::ui::workspace_tab_strip_tabs(
                                            "web-tab-strip-scroll",
                                            tabs.into_iter().map(
                                            |(index, path, title, pinned, active, divider)| {
                                                let preview_workspace = cx.weak_entity();
                                                let preview_path = path.clone();
                                                let tab = tft_app::ui::workspace_tab(
                                                    SharedString::from(format!(
                                                        "tab-{index}-{path}"
                                                    )),
                                                    active,
                                                    true,
                                                    &theme,
                                                );
                                                tft_app::ui::hover_row(tab, move |over, anchor, modifiers, _, app| {
                                                    let Some(workspace) = preview_workspace.upgrade() else {
                                                        return;
                                                    };
                                                    let path = preview_path.clone();
                                                    workspace
                                                        .update(app, |this, cx| {
                                                            let node = this.vault.lookup(&path).ok();
                                                            this.file_tree_row_hover(
                                                                node,
                                                                path,
                                                                over,
                                                                anchor,
                                                                modifiers,
                                                                tft_app::page_preview::Source::TabHeader,
                                                                cx,
                                                            );
                                                        });
                                                })
                                                .flex()
                                                .when(divider, |tab| {
                                                    tab.child(gpui::deferred(
                                                        tft_app::ui::workspace_tab_divider(&theme),
                                                    ))
                                                })
                                                .when(tab_drop_boundary == Some(index), |tab| {
                                                    tab.child(gpui::deferred(
                                                        tft_app::ui::workspace_tab_drop_indicator(
                                                            false, &theme,
                                                        ),
                                                    ))
                                                })
                                                .when(
                                                    tab_drop_boundary == Some(index + 1)
                                                        && index + 1 == tab_count,
                                                    |tab| {
                                                        tab.child(gpui::deferred(
                                                            tft_app::ui::workspace_tab_drop_indicator(
                                                                true, &theme,
                                                            ),
                                                        ))
                                                    },
                                                )
                                                .items_center()
                                                .cursor_pointer()
                                                .on_drag(
                                                    TabReorderDrag {
                                                        source: tft_app::TabDragSource {
                                                            group_id: active_group_id,
                                                            tab_index: index,
                                                        },
                                                        title: title.clone().into(),
                                                    },
                                                    |drag, _, _, cx| {
                                                        let title = drag.title.clone();
                                                        cx.new(|_| TabDragPreview { title })
                                                    },
                                                )
                                                .on_drag_move(cx.listener(
                                                    move |this,
                                                          event: &DragMoveEvent<TabReorderDrag>,
                                                          _,
                                                          cx| {
                                                                        let bounds = [(
                                                            index,
                                                            f32::from(event.bounds.left()),
                                                            f32::from(event.bounds.right()),
                                                        )];
                                                        let boundary = tft_app::workspace::nearest_tab_drop_boundary(
                                                            f32::from(event.event.position.x),
                                                            &bounds,
                                                        )
                                                        .map(|(boundary, _)| boundary)
                                                        .unwrap_or(index);
                                                        if this.tab_drop_boundary != Some(boundary) {
                                                            this.tab_drop_boundary = Some(boundary);
                                                            cx.notify();
                                                        }
                                                    },
                                                ))
                                                .on_drop(cx.listener(
                                                    move |this,
                                                          drag: &TabReorderDrag,
                                                          window,
                                                          cx| {
                                                        let boundary = this
                                                            .tab_drop_boundary
                                                            .take()
                                                            .unwrap_or(index);
                                                        if drag.source.group_id == active_group_id {
                                                            this.reorder_tab(
                                                                active_group_id,
                                                                drag.source.tab_index,
                                                                boundary,
                                                                window,
                                                                cx,
                                                            );
                                                        } else {
                                                            this.transfer_tab_between_groups(
                                                                drag.source.group_id,
                                                                drag.source.tab_index,
                                                                active_group_id,
                                                                boundary,
                                                                window,
                                                                cx,
                                                            );
                                                        }
                                                    },
                                                ))
                                                .on_click(cx.listener(
                                                    move |this, _, window, cx| {
                                                        this.activate_tab(index, window, cx)
                                                    },
                                                ))
                                                .on_mouse_down(
                                                    gpui::MouseButton::Middle,
                                                    cx.listener(move |this, _, window, cx| {
                                                        this.close_tab(index, window, cx)
                                                    }),
                                                )
                                                .on_mouse_down(
                                                    MouseButton::Right,
                                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.activate_group(active_group_id, cx);
                                                        this.file_tree_context_menu = None;
                                                        this.tab_context_menu =
                                                            Some(TabContextMenu {
                                                            position: event.position,
                                                            group: active_group_id,
                                                            index,
                                                        });
                                                        cx.notify();
                                                    }),
                                                )
                                                .child(tft_app::ui::workspace_tab_content(
                                                    title,
                                                        tft_app::ui::workspace_tab_close_button(
                                                            format!("close-tab-{index}"),
                                                            active,
                                                            pinned,
                                                            &theme,
                                                        )
                                                        .on_click(cx.listener(
                                                            move |this, _, window, cx| {
                                                                cx.stop_propagation();
                                                            if pinned {
                                                                this.activate_tab(index, window, cx);
                                                                this.toggle_tab_pin(index, cx);
                                                            } else {
                                                                this.close_tab(index, window, cx);
                                                            }
                                                            },
                                                        )),
                                                    active,
                                                    &theme,
                                        ))
                                                .into_any_element()
                                            },
                                            ),
                                            tft_app::ui::workspace_new_tab_button("web-new-tab", &theme)
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.new_tab(cx);
                                                })),
                                            None,
                                    )),
                            ))
                            .when(self.model.groups.len() == 1, |area| area.child(
                                tft_app::ui::workspace_document_header(
                                    tft_app::ui::workspace_view_header_title()
                                            .text_ellipsis()
                                            .when(!breadcrumbs.is_empty(), |header| {
                                                header.child(breadcrumb).child(
                                                    tft_app::ui::workspace_breadcrumb_separator(
                                                        &theme,
                                                    ),
                                                )
                                            })
                                            .child(active_title),
                                    tft_app::ui::workspace_view_header_tools(
                                            "web-document-header-tools",
                                        )
                                        .when(active_mode != ViewMode::Terminal, |tools| {
                                            tools
                                                .child(
                                                    tft_app::ui::workspace_graph_engine_button(
                                                        "web-graph",
                                                        "web-graph",
                                                        false,
                                                        active_mode == ViewMode::Graph
                                                            && !radial_tree_active,
                                                        &theme,
                                                    )
                                                    .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.toggle_graph_view(
                                                                        active_group_id,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                    )),
                                                )
                                                .child(
                                                    tft_app::ui::workspace_graph_engine_button(
                                                        "web-radial-tree",
                                                        "web-radial-tree",
                                                        true,
                                                        active_mode == ViewMode::Graph
                                                            && radial_tree_active,
                                                        &theme,
                                                    )
                                                    .on_click(cx.listener(
                                                                move |this, _, window, cx| {
                                                                    this.show_radial_tree(
                                                                        active_group_id,
                                                                        window,
                                                                        cx,
                                                                    );
                                                                },
                                                    )),
                                                )
                                        })
                                        .when(
                                            tft_app::workspace::workspace_header_shows_mode_switch(
                                                active_tab.and_then(|tab| tab.path.as_deref()),
                                                active_tab.map_or(ViewMode::default_editing(), |tab| tab.mode),
                                            ),
                                            |tools| {
                                                tools.child(
                                                    tft_app::ui::icon_button(
                                                        "web-mode", mode_icon, &theme,
                                                    )
                                                    .on_click(cx.listener(|this, _, window, cx| {
                                                        this.toggle_view(window, cx)
                                                    })),
                                                )
                                            },
                                        )
                                        .when(drive_controls && active_document_is_markdown, |tools| {
                                            tools.child(
                                            tft_app::ui::header_button(
                                                "web-save-drive",
                                                "check",
                                                "Save to Drive",
                                                false,
                                                &theme,
                                            )
                                            .on_click(
                                                cx.listener(|_, _, _, cx| {
                                                    cx.emit(WebWorkspaceEvent::SaveRequested)
                                                }),
                                            ),
                                        )
                                    }),
                                    &theme,
                            )
                            ))
                            .child(
                                div()
                                    .relative()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_h_0()
                                    .child(main_content),
                            ),
                    ),
            )
            .children(file_tree_context_menu)
            .children(tab_context_menu)
            .children(editor_context_menu)
            .children(quick_switcher_overlay)
            .children(self.command_palette_open.then(|| self.command_palette.clone()))
            .children(preview_overlays)
    }
}

