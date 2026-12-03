use super::*;

impl WebWorkspace {
    pub fn from_vault_with_state(
        vault: VaultData,
        initial_node: Option<NodeId>,
        saved_state: Option<String>,
        app_config: tft_formats::config::AppConfig,
        switcher_config: tft_formats::config::SwitcherConfig,
        page_preview_config: tft_formats::config::PagePreviewConfig,
        graph_config: tft_formats::config::GraphConfig,
        hotkeys: tft_formats::config::Hotkeys,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let restored_state = saved_state
            .as_deref()
            .and_then(|state| serde_json::from_str::<serde_json::Value>(state).ok());
        let canvas_viewports = restored_state
            .as_ref()
            .and_then(|state| state.get("canvasViewports"))
            .and_then(serde_json::Value::as_object)
            .map(|viewports| {
                viewports
                    .iter()
                    .filter_map(|(path, value)| {
                        let node = vault.lookup(path).ok()?;
                        let zoom = value
                            .get("zoom")
                            .and_then(serde_json::Value::as_f64)
                            .filter(|zoom| zoom.is_finite())
                            .unwrap_or(1.0)
                            .clamp(0.25, 4.0) as f32;
                        let pan = value.get("pan").and_then(serde_json::Value::as_array);
                        let pan_x = pan
                            .and_then(|pan| pan.first())
                            .and_then(serde_json::Value::as_f64)
                            .filter(|value| value.is_finite())
                            .unwrap_or(0.0)
                            .clamp(-10_000.0, 10_000.0) as f32;
                        let pan_y = pan
                            .and_then(|pan| pan.get(1))
                            .and_then(serde_json::Value::as_f64)
                            .filter(|value| value.is_finite())
                            .unwrap_or(0.0)
                            .clamp(-10_000.0, 10_000.0) as f32;
                        Some((
                            node,
                            WebCanvasViewport {
                                zoom,
                                pan: (pan_x, pan_y),
                            },
                        ))
                    })
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        let graph_panel_open = restored_state
            .as_ref()
            .and_then(|state| state.get("graphPanelOpen"))
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(true);
        let graph_local_center = restored_state
            .as_ref()
            .and_then(|state| state.get("graphLocalCenter"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .filter(|path| vault.lookup(path).is_ok());
        let graph_scope = restored_state
            .as_ref()
            .and_then(|state| state.get("graphScope"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .filter(|scope| !scope.is_empty());
        let graph_local_options = restored_state
            .as_ref()
            .and_then(|state| state.get("graphLocalOptions"));
        let graph_local_options = WebLocalGraphOptions {
            jumps: graph_local_options
                .and_then(|state| state.get("jumps"))
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 5) as u32,
            backlinks: graph_local_options
                .and_then(|state| state.get("backlinks"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            forelinks: graph_local_options
                .and_then(|state| state.get("forelinks"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
            interlinks: graph_local_options
                .and_then(|state| state.get("interlinks"))
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false),
        };
        let loaded_texts = vault
            .text_entries()
            .map(|(node, _)| node)
            .collect::<std::collections::HashSet<_>>();
        let mut tree = FileTree::from_vault(&vault);
        let mut model = WorkspaceModel::new(ViewMode::default_editing());
        let mut recent_files = Vec::new();
        let mut restored_active = None;
        let mut restored_tabs = false;
        let mut sidebar_width = tft_app::theme::SIDEBAR_WIDTH;
        if let Some(state) =
            saved_state.and_then(|state| serde_json::from_str::<serde_json::Value>(&state).ok())
        {
            if let Some(tabs) = state.get("tabs").and_then(serde_json::Value::as_array) {
                let restored = restore_web_tabs(&vault, tabs);
                if !restored.is_empty() {
                    restored_tabs = true;
                    let active = state
                        .get("activeTab")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0) as usize;
                    let group = model
                        .active_mut()
                        .expect("new workspace has an active group");
                    group.tabs = restored;
                    group.active_tab = active.min(group.tabs.len() - 1);
                    restored_active = group.active().and_then(|tab| tab.node);
                }
            }
            if let Some(saved_groups) = state.get("groups").and_then(serde_json::Value::as_array) {
                let mut restored_groups = Vec::new();
                let mut seen = std::collections::HashSet::new();
                for saved in saved_groups {
                    let Some(id) = saved.get("id").and_then(serde_json::Value::as_u64) else {
                        continue;
                    };
                    if !seen.insert(id) {
                        continue;
                    }
                    let Some(saved_tabs) = saved.get("tabs").and_then(serde_json::Value::as_array)
                    else {
                        continue;
                    };
                    let mut tabs = restore_web_tabs(&vault, saved_tabs);
                    if tabs.is_empty() {
                        tabs.push(Tab::empty(ViewMode::default_editing()));
                    }
                    let mut group = TabGroup::new(id, ViewMode::default_editing());
                    group.active_tab = saved
                        .get("activeTab")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0) as usize;
                    group.active_tab = group.active_tab.min(tabs.len() - 1);
                    group.tabs = tabs;
                    restored_groups.push(group);
                }
                if !restored_groups.is_empty() {
                    let ids = restored_groups
                        .iter()
                        .map(|group| group.id)
                        .collect::<Vec<_>>();
                    let restored_layout = state
                        .get("layout")
                        .and_then(parse_web_layout)
                        .filter(|layout| layout_matches_group_ids(layout, &ids))
                        .map(|layout| match layout {
                            Layout::Group(id) => {
                                Layout::split(SplitDirection::Vertical, vec![Layout::Group(id)])
                            }
                            layout => layout,
                        });
                    model.layout = restored_layout.unwrap_or_else(|| {
                        Layout::split(
                            SplitDirection::Vertical,
                            ids.iter().copied().map(Layout::Group).collect(),
                        )
                    });
                    model.groups = restored_groups;
                    let restored_active_group = state
                        .get("activeGroup")
                        .and_then(serde_json::Value::as_u64)
                        .filter(|id| ids.contains(id))
                        .unwrap_or(ids[0]);
                    model.activate_group(restored_active_group);
                    restored_tabs = true;
                    restored_active = model
                        .active()
                        .and_then(|group| group.active())
                        .and_then(|tab| tab.node);
                }
            }
            model.sidebar.visible = state
                .get("leftVisible")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true);
            sidebar_width = state
                .get("dockWidth")
                .and_then(serde_json::Value::as_f64)
                .map(|width| width.clamp(150.0, 600.0) as f32)
                .unwrap_or(sidebar_width);
            model.sidebar.tab = match state.get("leftTab").and_then(serde_json::Value::as_str) {
                Some("search") => SidebarTab::Search,
                _ => SidebarTab::Files,
            };
            if let Some(order) = state
                .get("sortOrder")
                .and_then(serde_json::Value::as_str)
                .and_then(SortOrder::parse)
            {
                tree.set_sort(order);
            }
            if let Some(folders) = state
                .get("expandedFolders")
                .and_then(serde_json::Value::as_array)
            {
                // Lazy folders have no children until expanded; restoring
                // them as expanded would show a down arrow over an empty row.
                let folders = folders
                    .iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter(|path| {
                        vault
                            .lookup(path)
                            .ok()
                            .is_some_and(|node| !vault.children(node).is_empty())
                    })
                    .map(str::to_owned)
                    .collect();
                tree.expand_folders(&folders);
            }
            recent_files = state
                .get("recentFiles")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_str)
                .filter(|path| vault.lookup(path).is_ok())
                .take(50)
                .map(str::to_owned)
                .collect();
        }
        let active_node = if restored_tabs {
            restored_active
        } else {
            initial_node
        };
        let embed_source = Arc::new(WebEmbedSource::new(&vault));
        let editor = cx.new(|cx| Editor::new(window, cx));
        editor.update(cx, |editor, cx| {
            editor.set_vault(
                Some(embed_source.clone()),
                reading::BuildOptions::default(),
                cx,
            );
        });
        let reading = cx.new(ReadingView::new);
        let pdf = cx.new(PdfView::new);
        let group_id = model.active_group;
        let mut group_views = std::collections::HashMap::new();
        for group in model.groups.iter().filter(|group| group.id != group_id) {
            let editor = cx.new(|cx| Editor::new(window, cx));
            editor.update(cx, |editor, cx| {
                editor.set_vault(
                    Some(embed_source.clone()),
                    reading::BuildOptions::default(),
                    cx,
                );
            });
            let reading = cx.new(ReadingView::new);
            let pdf = cx.new(PdfView::new);
            if let Some(tab) = group.active() {
                let path = tab.path.clone().unwrap_or_default();
                let text = tab
                    .node
                    .map_or_else(String::new, |node| document_text(&vault, node));
                let offset = tab
                    .history
                    .get(tab.history_ix.saturating_sub(1))
                    .map(|entry| entry.offset)
                    .unwrap_or(0);
                editor.update(cx, |editor, cx| {
                    editor.set_workspace_document(path.clone(), text.clone(), tab.mode, cx);
                    editor.reveal_offset(offset, cx);
                });
                if tab.mode == ViewMode::Reading {
                    if let Some(node) = tab.node {
                        let source = VaultEmbedSource::new(&vault);
                        let model = reading::build_with(
                            &path,
                            &text,
                            &source,
                            reading::BuildOptions::default(),
                        );
                        reading.update(cx, |reader, cx| reader.set_note(Some(path), model, cx));
                        let _ = node;
                    }
                }
            }
            group_views.insert(
                group.id,
                GroupViews {
                    editor,
                    reading,
                    pdf,
                },
            );
        }
        let search_input = cx.new(|cx| TextInput::new("Search vault…", cx));
        let quick_switcher_input = cx.new(|cx| TextInput::new("Search files by name…", cx));
        let command_palette = cx.new(CommandPalette::new);
        let file_preview_views = (0..WEB_PREVIEW_DEPTH_LIMIT)
            .map(|_| cx.new(ReadingView::new))
            .collect::<Vec<_>>();
        let graph_search_input = cx.new(|cx| TextInput::new("Search files…", cx));
        graph_search_input.update(cx, |input, cx| {
            input.set_text(graph_config.search.clone().unwrap_or_default(), cx)
        });
        let graph_group_input = cx.new(|cx| TextInput::new("Enter query…", cx));
        let tree_focus = cx.focus_handle();
        let title_focus = cx.focus_handle();
        let search_documents = build_search_index(&vault);
        let excluded = tft_search::ExcludeFilters::new(app_config.ignore_filters());
        let (graph_data, graph_layout) = build_web_graph(
            &vault,
            &search_documents,
            &excluded,
            &graph_config,
            graph_scope.as_deref(),
            graph_local_center.as_deref(),
            graph_local_options,
        );
        let subscriptions = vec![
            cx.subscribe_in(
                &command_palette,
                window,
                |this, _, event: &PaletteEvent, window, cx| match event {
                    PaletteEvent::Run(id) => {
                        this.command_palette_open = false;
                        this.recent_commands.retain(|recent| recent != id);
                        this.recent_commands.insert(0, id.clone());
                        this.recent_commands.truncate(20);
                        match id.as_str() {
                            "switcher:open" => this.open_quick_switcher(window, cx),
                            "workspace:new-tab" => this.new_tab(cx),
                            "workspace:close" => {
                                let index = this.model.active().map(|group| group.active_tab);
                                if let Some(index) = index {
                                    let pinned = this
                                        .model
                                        .active()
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
                                let active_index =
                                    this.model.active().map(|group| group.active_tab);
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
                            "workspace:undo-close-pane" => this.undo_close_tab(window, cx),
                            "workspace:toggle-pin" => {
                                let index = this.model.active().map(|group| group.active_tab);
                                if let Some(index) = index {
                                    this.toggle_tab_pin(index, cx);
                                }
                            }
                            "workspace:split-vertical" => {
                                this.split_active_group(SplitDirection::Vertical, window, cx)
                            }
                            "workspace:split-horizontal" => {
                                this.split_active_group(SplitDirection::Horizontal, window, cx)
                            }
                            "workspace:close-tab-group" => this.close_active_group(window, cx),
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
                            "markdown:add-metadata-property"
                            | "markdown:add-alias"
                            | "markdown:clear-metadata-properties"
                            | "editor:toggle-fold-properties" => {
                                this.run_metadata_command(id, window, cx)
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
                            "editor:open-search-replace" => {
                                this.active_editor().update(cx, |editor, cx| {
                                    editor.open_find("", true, window, cx)
                                });
                            }
                            id if Self::is_markdown_editor_command(id) => {
                                this.run_markdown_editor_command(id, window, cx)
                            }
                            "editor:follow-link" => {
                                this.follow_editor_link(false, false, window, cx)
                            }
                            "editor:open-link-in-new-leaf" => {
                                this.follow_editor_link(true, false, window, cx)
                            }
                            "editor:open-link-in-new-split" => {
                                this.follow_editor_link(false, true, window, cx)
                            }
                            "file-explorer:open" => this.open_files(false, window, cx),
                            "file-explorer:reveal-active-file" => {
                                this.open_files(true, window, cx)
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
                            "app:toggle-left-sidebar" => this.toggle_sidebar(cx),
                            _ => {}
                        }
                        cx.notify();
                    }
                    PaletteEvent::Close => {
                        this.command_palette_open = false;
                        this.focus_editor(window, cx);
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &quick_switcher_input,
                |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Changed => {
                        this.quick_switcher_selected = 0;
                        cx.notify();
                    }
                    InputEvent::Down => {
                        let count = this.quick_switcher_results(cx).len();
                        if count > 0 {
                            this.quick_switcher_selected = tft_app::selection_step(
                                Some(this.quick_switcher_selected),
                                count,
                                1,
                                true,
                            )
                            .unwrap_or(0);
                            cx.notify();
                        }
                    }
                    InputEvent::Up => {
                        let count = this.quick_switcher_results(cx).len();
                        if count > 0 {
                            this.quick_switcher_selected = tft_app::selection_step(
                                Some(this.quick_switcher_selected),
                                count,
                                -1,
                                true,
                            )
                            .unwrap_or(0);
                            cx.notify();
                        }
                    }
                    InputEvent::Submit => this.open_quick_switcher_selection(cx),
                    InputEvent::Cancel => {
                        this.quick_switcher_open = false;
                        this.pending_quick_switcher_focus_restore = true;
                        cx.notify();
                    }
                },
            ),
            cx.subscribe(
                &search_input,
                |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Changed => this.rerun_search(cx),
                    InputEvent::Down if !this.search_hits.is_empty() => {
                        this.move_search_focus(1, cx);
                    }
                    InputEvent::Up if !this.search_hits.is_empty() => {
                        this.move_search_focus(-1, cx);
                    }
                    InputEvent::Submit if !this.search_hits.is_empty() => {
                        if let Some(selected) = this.selected_search_hit {
                            let offset = this.selected_search_match.and_then(|(hit, snippet)| {
                                (hit == selected)
                                    .then(|| {
                                        this.search_hits
                                            .get(hit)?
                                            .snippets
                                            .get(snippet)
                                            .map(|line| line.offset)
                                    })
                                    .flatten()
                            });
                            this.pending_search_open = Some((selected, offset));
                        }
                        cx.notify();
                    }
                    InputEvent::Cancel => {
                        if this.selected_search_hit.take().is_some() {
                            this.selected_search_match = None;
                            cx.notify();
                        } else if this.model.sidebar.tab == SidebarTab::Search {
                            this.model.sidebar.select(SidebarTab::Files);
                            cx.notify();
                            this.emit_workspace_state(cx);
                        }
                    }
                    _ => {}
                },
            ),
            cx.subscribe(
                &graph_group_input,
                |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Submit => this.commit_graph_group(cx),
                    InputEvent::Cancel => {
                        this.graph_editing_group = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.subscribe(
                &graph_search_input,
                |this, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Changed) {
                        let query = input.read(cx).text().trim().to_owned();
                        this.graph_config.search = (!query.is_empty()).then_some(query);
                        this.schedule_graph_rebuild(cx, true);
                    }
                },
            ),
        ];
        let mut subscriptions = subscriptions;
        for (depth, preview_view) in file_preview_views.iter().enumerate() {
            subscriptions.push(cx.subscribe_in(
                preview_view,
                window,
                move |this, _, event: &ReadingEvent, window, cx| {
                    let Some(source_path) = this
                        .file_previews
                        .get(depth)
                        .and_then(Option::as_ref)
                        .map(|item| item.path.clone())
                    else {
                        return;
                    };
                    match event {
                        ReadingEvent::OpenLink(target) => {
                            this.hide_file_preview(cx);
                            this.follow_link_target(
                                target.clone(),
                                false,
                                Some(source_path),
                                window,
                                cx,
                            );
                        }
                        ReadingEvent::OpenLinkInNewTab(target) => {
                            this.hide_file_preview(cx);
                            this.follow_link_target(
                                target.clone(),
                                true,
                                Some(source_path),
                                window,
                                cx,
                            );
                        }
                        ReadingEvent::Hover(hover) => this.link_preview_hover(
                            hover.clone(),
                            source_path,
                            tft_app::page_preview::Source::Reading,
                            depth + 1,
                            cx,
                        ),
                        _ => {}
                    }
                },
            ));
        }

        if let Some(node) = active_node {
            let path = vault.path(node).unwrap_or_default().to_owned();
            if let Some(tab) = model.active_mut().and_then(|group| group.active_mut()) {
                if tab.node != Some(node) {
                    tab.open_node(node, path.clone(), ViewMode::default_editing(), 0);
                }
            }
            if !recent_files.iter().any(|recent| recent == &path) {
                recent_files.insert(0, path.clone());
            }
            let text = document_text(&vault, node);
            let offset = model
                .active()
                .and_then(|group| group.active())
                .and_then(|tab| tab.history.get(tab.history_ix.saturating_sub(1)))
                .map(|entry| entry.offset)
                .unwrap_or(0);
            let mode = model
                .active()
                .and_then(|group| group.active())
                .map(|tab| tab.mode)
                .unwrap_or(ViewMode::default_editing());
            editor.update(cx, |editor, cx| {
                editor.set_workspace_document(path, text, mode, cx);
                editor.reveal_offset(offset, cx);
            });
        }

        let focus = editor.read(cx).focus_handle_ref().clone();
        window.focus(&focus, cx);
        let mut recent_group_order = vec![model.active_group];
        recent_group_order.extend(
            model
                .groups
                .iter()
                .map(|group| group.id)
                .filter(|group| *group != model.active_group),
        );
        let mut view = Self {
            graph_data: Arc::new(graph_data),
            graph_layout: Arc::new(Mutex::new(graph_layout)),
            graph_config,
            graph_previous_modes: HashMap::new(),
            radial_trees: HashMap::new(),
            radial_tree_active: std::collections::HashSet::new(),
            pending_radial_open: None,
            graph_panel_open,
            graph_search_input,
            graph_group_input,
            graph_editing_group: None,
            graph_local_center,
            graph_scope,
            graph_local_options,
            graph_simulation_started: std::cell::Cell::new(false),
            graph_refresh_generation: 0,
            graph_scale: std::cell::Cell::new(1.0),
            graph_offset: std::cell::Cell::new((0.0, 0.0)),
            graph_drag_start: std::cell::Cell::new(None),
            graph_drag_moved: std::cell::Cell::new(false),
            graph_hovered: std::cell::Cell::new(None),
            graph_slider_drag: std::cell::Cell::new(None),
            group_views,
            embed_source,
            title_editing: WebTitleEditing {
                focus: title_focus,
                editing: None,
                layouts: HashMap::new(),
            },
            command_palette,
            command_palette_open: false,
            recent_commands: Vec::new(),
            file_preview_views,
            file_preview_pending: None,
            file_previews: vec![None; WEB_PREVIEW_DEPTH_LIMIT],
            preview_editors: HashMap::new(),
            file_preview_generation: 0,
            file_preview_hide_generation: 0,
            file_preview_pointer_over: vec![false; WEB_PREVIEW_DEPTH_LIMIT],
            hovered_preview_link: None,
            hovered_preview_file: None,
            search_input,
            quick_switcher_input,
            quick_switcher_open: false,
            quick_switcher_selected: 0,
            pending_quick_switcher_focus_restore: false,
            pending_quick_switcher_open: None,
            search_hits: Vec::new(),
            selected_search_hit: None,
            selected_search_match: None,
            search_scroll_handles: RefCell::default(),
            search_matching_case: false,
            search_extra_context: false,
            search_explain: false,
            search_settings_open: false,
            search_sort: SortOrder::default(),
            search_sort_menu_open: false,
            search_collapse_all: false,
            search_toggled_paths: std::collections::HashSet::new(),
            pending_search_open: None,
            search_error: None,
            search_generation: 0,
            search_documents,
            requested_text: std::collections::HashSet::new(),
            loaded_texts,
            loaded_folders: std::collections::HashSet::new(),
            requested_folders: std::collections::HashSet::new(),
            loading_folders: std::collections::HashSet::new(),
            vault_menu_open: false,
            recent_files,
            excluded,
            switcher_config,
            app_config,
            page_preview_config,
            hotkeys,
            media_previews: HashMap::new(),
            media_preview_loading: std::collections::HashSet::new(),
            media_preview_errors: HashMap::new(),
            canvas_scenes: HashMap::new(),
            canvas_origin: std::rc::Rc::new(std::cell::Cell::new((0.0, 0.0))),
            canvas_viewports,
            canvas_background_drag: None,
            canvas_loading: std::collections::HashSet::new(),
            canvas_errors: HashMap::new(),
            canvas_saving: std::collections::HashSet::new(),
            canvas_drag: None,
            canvas_card_editor: None,
            audio_ticking: std::collections::HashSet::new(),
            pdf_loading: std::collections::HashSet::new(),
            pdf_loaded: std::collections::HashSet::new(),
            pdf_errors: HashMap::new(),
            vault,
            tree,
            tree_selection: Default::default(),
            tree_focus,
            tree_focused_key: None,
            file_tree_context_menu: None,
            tab_context_menu: None,
            editor_context_menu: None,
            sidebar_width,
            dock_dragging: false,
            narrow_sidebar_open: false,
            narrow_viewport: false,
            tab_drop_boundary: None,
            tab_drop_zone: None,
            split_dragging: None,
            model,
            closed_tab_history: tft_app::workspace::ClosedTabHistory::default(),
            pending_link: None,
            pending_link_source: None,
            last_link_event: String::new(),
            recent_group_order,
            last_web_action: String::new(),
            group_subscriptions: std::collections::HashMap::new(),
            vault_name: "Vault".into(),
            drive_controls: false,
            _subscriptions: subscriptions,
        };
        let mut custom_bindings = Vec::new();
        for (id, hotkeys) in &view.hotkeys {
            if !WEB_COMMANDS.contains(&id.as_str()) || id == "app:toggle-left-sidebar" {
                continue;
            }
            for hotkey in hotkeys {
                for keys in browser_keystrokes(hotkey) {
                    custom_bindings.push(KeyBinding::new(
                        &keys,
                        RunWebCommand {
                            id: id.clone(),
                            binding: Some(keys.clone()),
                        },
                        None,
                    ));
                }
            }
        }
        cx.bind_keys(custom_bindings);
        view.register_group_views(group_id, editor, reading, pdf, cx);
        let other_groups = view
            .group_views
            .keys()
            .copied()
            .filter(|id| *id != group_id)
            .collect::<Vec<_>>();
        for id in other_groups {
            view.attach_group_view_subscriptions(id, cx);
        }
        let active_image_nodes = view
            .model
            .groups
            .iter()
            .filter_map(|group| group.active().and_then(|tab| tab.node))
            .filter(|node| {
                matches!(
                    view.vault.node(*node).map(|entry| &entry.kind),
                    Some(NodeKind::File(meta))
                        if matches!(meta.kind, tft_formats::FileKind::Image | tft_formats::FileKind::Audio | tft_formats::FileKind::Video)
                )
            })
            .collect::<Vec<_>>();
        for node in active_image_nodes {
            view.load_image_preview(node, cx);
        }
        let active_pdf_nodes = view
            .model
            .groups
            .iter()
            .filter_map(|group| group.active().and_then(|tab| tab.node))
            .filter(|node| {
                matches!(
                    view.vault.node(*node).map(|entry| &entry.kind),
                    Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Pdf
                )
            })
            .collect::<Vec<_>>();
        for node in active_pdf_nodes {
            view.load_pdf(node, cx);
        }
        let active_canvas_nodes = view
            .model
            .groups
            .iter()
            .filter_map(|group| group.active().and_then(|tab| tab.node))
            .filter(|node| {
                matches!(
                    view.vault.node(*node).map(|entry| &entry.kind),
                    Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Canvas
                )
            })
            .collect::<Vec<_>>();
        for node in active_canvas_nodes {
            view.load_canvas(node, cx);
        }
        view.publish_test_state();
        view
    }
}

impl WebWorkspace {
    #[cfg(feature = "browser-test")]
    pub fn from_vault(
        vault: VaultData,
        initial_node: Option<NodeId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::from_vault_with_state(
            vault,
            initial_node,
            None,
            tft_formats::config::AppConfig::default(),
            tft_formats::config::SwitcherConfig::default(),
            tft_formats::config::PagePreviewConfig::default(),
            tft_formats::config::GraphConfig::default(),
            tft_formats::config::Hotkeys::new(),
            window,
            cx,
        )
    }

    #[cfg(feature = "browser-test")]
    pub fn from_documents(
        documents: Vec<NoteDocument>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial_path = documents.first().map(|doc| doc.path.clone());
        let files = documents
            .iter()
            .map(|doc| VaultFile {
                path: doc.path.clone(),
                kind: tft_formats::FileKind::from_path(&doc.path),
                size: doc.contents.len() as u64,
                mtime: 0,
                ctime: 0,
            })
            .collect::<Vec<_>>();
        let mut folders = BTreeSet::new();
        let mut texts = std::collections::HashMap::new();
        for doc in &documents {
            if let Some((directory, _)) = doc.path.rsplit_once('/') {
                let mut parent = String::new();
                for segment in directory.split('/') {
                    if !parent.is_empty() {
                        parent.push('/');
                    }
                    parent.push_str(segment);
                    folders.insert(parent.clone());
                }
            }
            texts.insert(doc.path.clone(), Arc::new(doc.contents.clone()));
        }

        let vault = VaultData::from_flat(files, folders.into_iter().collect(), texts);
        let initial_node = initial_path.and_then(|path| vault.lookup(&path).ok());
        Self::from_vault(vault, initial_node, window, cx)
    }
}
