use super::*;

impl WebWorkspace {
    pub(super) fn render_group_chrome(
        &self,
        group_id: u64,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(group) = self.model.group(group_id) else {
            return div().into_any_element();
        };
        let active_group = self.model.active_group == group_id;
        let active_index = group.active_tab;
        let active_tab = group.active();
        let mode = active_tab.map_or(ViewMode::default_editing(), |tab| tab.mode);
        let active_document_is_markdown =
            self.is_markdown_node(active_tab.and_then(|tab| tab.node));
        let title = tft_app::workspace::workspace_leaf_title(
            active_tab.and_then(|tab| tab.path.as_deref()),
            mode,
        );
        let can_back = active_tab.is_some_and(|tab| tab.history_ix > 1);
        let can_forward = active_tab.is_some_and(|tab| tab.history_ix < tab.history.len());
        let tab_count = group.tabs.len();
        let tab_drop_boundary = self.tab_drop_boundary;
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
                        SharedString::from(format!("web-pane-crumb-{group_id}-{index}")),
                        label,
                        theme,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_group(group_id, cx);
                        this.tree.reveal(&path);
                        this.model.dock.show(LeftTab::Files);
                        this.set_left_dock_visible(true, cx);
                    }))
                    .into_any_element()
                })
                .collect::<Vec<_>>(),
            theme,
        );
        let tab_rows = group
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| {
                let active = index == active_index;
                let pinned = tab.pinned;
                let tab_title =
                    tft_app::workspace::workspace_leaf_title(tab.path.as_deref(), tab.mode);
                let divider = !active && index + 1 != active_index && index + 1 != tab_count;
                (index, tab.path.clone(), tab_title, active, pinned, divider)
            })
            .collect::<Vec<_>>();
        let mode_icon = tft_app::ui::workspace_document_mode_icon(mode);
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .child(
                tft_app::ui::workspace_tab_strip_shell(theme)
                    .when(!self.model.dock.visible && active_group, |strip| {
                        strip.child(
                            tft_app::ui::icon_button_with_id(
                                SharedString::from(format!("pane-sidebar-restore-{group_id}")),
                                SharedString::from(format!("pane-sidebar-restore-{group_id}")),
                                "panel-left",
                                theme,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_left_dock_visible(true, cx);
                            })),
                        )
                    })
                    .child(tft_app::ui::workspace_tab_strip_navigation(
                        tft_app::ui::icon_button_with_id(
                            SharedString::from(format!("pane-back-{group_id}")),
                            SharedString::from(format!("pane-back-{group_id}")),
                            "arrow-left",
                            theme,
                        )
                        .when(!can_back, |button| button.opacity(0.4))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.activate_group(group_id, cx);
                                this.navigate_history(false, window, cx);
                            },
                        )),
                        tft_app::ui::icon_button_with_id(
                            SharedString::from(format!("pane-forward-{group_id}")),
                            SharedString::from(format!("pane-forward-{group_id}")),
                            "arrow-right",
                            theme,
                        )
                        .when(!can_forward, |button| button.opacity(0.4))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.activate_group(group_id, cx);
                                this.navigate_history(true, window, cx);
                            },
                        )),
                        theme,
                    ))
                    .child(tft_app::ui::workspace_tab_strip_tabs(
                        ("pane-tabs", group_id),
                        tab_rows.into_iter().map(
                            |(index, tab_path, tab_title, active, pinned, divider)| {
                                let preview_workspace = cx.weak_entity();
                                let preview_path = tab_path.clone();
                                let tab = tft_app::ui::workspace_tab(
                                    SharedString::from(format!("pane-tab-{group_id}-{index}")),
                                    active,
                                    active_group,
                                    theme,
                                );
                                tft_app::ui::hover_row(
                                    tab,
                                    move |over, anchor, modifiers, _, app| {
                                        let Some(workspace) = preview_workspace.upgrade() else {
                                            return;
                                        };
                                        let Some(path) = preview_path.clone() else {
                                            return;
                                        };
                                        workspace.update(app, |this, cx| {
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
                                    },
                                )
                                .when(divider, |tab| {
                                    tab.child(gpui::deferred(tft_app::ui::workspace_tab_divider(
                                        theme,
                                    )))
                                })
                                .when(tab_drop_boundary == Some(index), |tab| {
                                    tab.child(gpui::deferred(
                                        tft_app::ui::workspace_tab_drop_indicator(false, theme),
                                    ))
                                })
                                .cursor_pointer()
                                .on_drag(
                                    TabReorderDrag {
                                        source: tft_app::TabDragSource {
                                            group_id,
                                            tab_index: index,
                                        },
                                        title: tab_title.clone().into(),
                                    },
                                    |drag, _, _, cx| {
                                        let title = drag.title.clone();
                                        cx.new(|_| TabDragPreview { title })
                                    },
                                )
                                .on_drag_move(cx.listener(
                                    move |this, event: &DragMoveEvent<TabReorderDrag>, _, cx| {
                                        let bounds = [(
                                            index,
                                            f32::from(event.bounds.left()),
                                            f32::from(event.bounds.right()),
                                        )];
                                        let boundary =
                                            tft_app::workspace::nearest_tab_drop_boundary(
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
                                    move |this, drag: &TabReorderDrag, window, cx| {
                                        let boundary =
                                            this.tab_drop_boundary.take().unwrap_or(index);
                                        if drag.source.group_id == group_id {
                                            this.reorder_tab(
                                                group_id,
                                                drag.source.tab_index,
                                                boundary,
                                                window,
                                                cx,
                                            );
                                        } else {
                                            this.transfer_tab_between_groups(
                                                drag.source.group_id,
                                                drag.source.tab_index,
                                                group_id,
                                                boundary,
                                                window,
                                                cx,
                                            );
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.activate_group(group_id, cx);
                                    this.activate_tab(index, window, cx);
                                }))
                                .on_mouse_down(
                                    MouseButton::Middle,
                                    cx.listener(move |this, _, window, cx| {
                                        this.activate_group(group_id, cx);
                                        this.close_tab(index, window, cx);
                                    }),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.activate_group(group_id, cx);
                                        this.file_tree_context_menu = None;
                                        this.tab_context_menu = Some(TabContextMenu {
                                            position: event.position,
                                            group: group_id,
                                            index,
                                        });
                                        cx.notify();
                                    }),
                                )
                                .child(tft_app::ui::workspace_tab_content(
                                    tab_title,
                                    tft_app::ui::workspace_tab_close_button(
                                        SharedString::from(format!(
                                            "pane-tab-close-{group_id}-{index}"
                                        )),
                                        active,
                                        pinned,
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.activate_group(group_id, cx);
                                            if pinned {
                                                this.activate_tab(index, window, cx);
                                                this.toggle_tab_pin(index, cx);
                                            } else {
                                                this.close_tab(index, window, cx);
                                            }
                                        },
                                    )),
                                    active,
                                    theme,
                                ))
                                .into_any_element()
                            },
                        ),
                        tft_app::ui::workspace_new_tab_button(("pane-new-tab", group_id), theme)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_group(group_id, cx);
                                this.new_tab(cx);
                            })),
                        None,
                    )),
            )
            .child(tft_app::ui::workspace_document_header(
                tft_app::ui::workspace_view_header_title()
                    .text_ellipsis()
                    .when(!breadcrumbs.is_empty(), |header| {
                        header
                            .child(breadcrumb)
                            .child(tft_app::ui::workspace_breadcrumb_separator(theme))
                    })
                    .child(self.render_title(
                        group_id,
                        active_tab.and_then(|tab| tab.path.clone()),
                        title.into(),
                        active_group,
                        theme,
                        cx,
                    )),
                tft_app::ui::workspace_view_header_tools(("pane-tools", group_id))
                    .when(mode != ViewMode::Terminal, |tools| {
                        tools.child(
                            tft_app::ui::workspace_graph_engine_button(
                                SharedString::from(format!("pane-graph-{group_id}")),
                                SharedString::from(format!("pane-graph-{group_id}")),
                                false,
                                mode == ViewMode::Graph
                                    && !self.radial_tree_active.contains(&group_id),
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.toggle_graph_view(group_id, window, cx);
                                },
                            )),
                        )
                    })
                    .when(mode != ViewMode::Terminal, |tools| {
                        tools.child(
                            tft_app::ui::workspace_graph_engine_button(
                                SharedString::from(format!("pane-radial-tree-{group_id}")),
                                SharedString::from(format!("pane-radial-tree-{group_id}")),
                                true,
                                mode == ViewMode::Graph
                                    && self.radial_tree_active.contains(&group_id),
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.show_radial_tree(group_id, window, cx);
                                },
                            )),
                        )
                    })
                    .when(
                        self.model.groups.len() == 1
                            && tft_app::workspace::workspace_can_split(self.model.groups.len()),
                        |tools| {
                            tools
                                .child(
                                    tft_app::ui::icon_button_with_id(
                                        SharedString::from(format!("pane-split-right-{group_id}")),
                                        SharedString::from(format!("pane-split-right-{group_id}")),
                                        "separator-vertical",
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.activate_group(group_id, cx);
                                            this.split_active_group(
                                                SplitDirection::Vertical,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    tft_app::ui::icon_button_with_id(
                                        SharedString::from(format!("pane-split-down-{group_id}")),
                                        SharedString::from(format!("pane-split-down-{group_id}")),
                                        "separator-horizontal",
                                        theme,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.activate_group(group_id, cx);
                                            this.split_active_group(
                                                SplitDirection::Horizontal,
                                                window,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                        },
                    )
                    .when(
                        tft_app::workspace::workspace_header_shows_mode_switch(
                            active_tab.and_then(|tab| tab.path.as_deref()),
                            mode,
                        ),
                        |tools| {
                            tools.child(
                                tft_app::ui::icon_button_with_id(
                                    SharedString::from(format!("pane-mode-{group_id}")),
                                    SharedString::from(format!("pane-mode-{group_id}")),
                                    mode_icon,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.activate_group(group_id, cx);
                                        this.toggle_view(window, cx);
                                    },
                                )),
                            )
                        },
                    )
                    .when(
                        self.drive_controls && active_document_is_markdown,
                        |tools| {
                            tools.child(
                                tft_app::ui::header_button_with_id(
                                    SharedString::from(format!("pane-save-{group_id}")),
                                    SharedString::from(format!("pane-save-{group_id}")),
                                    "check",
                                    "Save to Drive",
                                    false,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.activate_group(group_id, cx);
                                        cx.emit(WebWorkspaceEvent::SaveRequested);
                                    },
                                )),
                            )
                        },
                    ),
                theme,
            ))
            .into_any_element()
    }

    pub(super) fn render_layout_content(
        &self,
        layout: &Layout,
        path: &mut Vec<usize>,
        mod_key: &str,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        match layout {
            Layout::Group(group_id) => {
                let id = *group_id;
                let Some(group) = self.model.group(*group_id) else {
                    return div().into_any_element();
                };
                let active = *group_id == self.model.active_group;
                let content = if let Some(tab) = group.active() {
                    if let Some(node) = tab.node.filter(|node| {
                        !matches!(
                            self.vault.node(*node).map(|node| &node.kind),
                            Some(NodeKind::File(meta))
                                if meta.kind == tft_formats::FileKind::Markdown
                        )
                    }) {
                        let is_pdf = matches!(
                            self.vault.node(node).map(|entry| &entry.kind),
                            Some(NodeKind::File(meta))
                                if meta.kind == tft_formats::FileKind::Pdf
                        );
                        if is_pdf && self.pdf_loaded.contains(&node) {
                            self.group_views
                                .get(group_id)
                                .map(|views| views.pdf.clone().into_any_element())
                                .unwrap_or_else(|| div().into_any_element())
                        } else {
                            self.render_drive_preview_notice(*group_id, node, theme, cx)
                        }
                    } else if tab.node.is_some_and(|node| {
                        matches!(
                            tab.mode,
                            ViewMode::Reading | ViewMode::LivePreview | ViewMode::Source
                        ) && !self.has_text(node)
                    }) {
                        // The lazy Drive read has not landed yet. Never mount
                        // an empty editor here: it would be editable, and its
                        // blank buffer could be written over the real note.
                        tft_app::ui::workspace_loading_notice(
                            "Loading note…",
                            "Fetching this note from Drive. Saving stays disabled until it arrives.",
                            theme,
                        )
                        .into_any_element()
                    } else {
                        match tab.mode {
                            ViewMode::Graph if self.radial_tree_active.contains(group_id) => self
                                .radial_trees
                                .get(group_id)
                                .map(|tree| tree.view.clone().into_any_element())
                                .unwrap_or_else(|| {
                                    self.render_graph_view(*group_id, theme.clone(), cx)
                                }),
                            ViewMode::Graph => self.render_graph_view(*group_id, theme.clone(), cx),
                            ViewMode::Search => tft_app::ui::workspace_search_view(
                                format!("web-search-pane-{group_id}"),
                                self.search_input.clone(),
                                self.render_search_controls(theme, cx),
                                self.render_search_results(
                                    format!("web-search-pane-results-{group_id}"),
                                    Some(*group_id),
                                    theme,
                                    cx,
                                ),
                                theme,
                            )
                            .capture_action(cx.listener(Self::capture_search_left))
                            .capture_action(cx.listener(Self::capture_search_right))
                            .into_any_element(),
                            ViewMode::Terminal => tft_app::ui::workspace_notice(
                                "Terminal is available in Desktop",
                                "Open a note in this pane to continue working on Web.",
                                tft_app::ui::workspace_empty_action(
                                    format!("web-terminal-open-note-{group_id}"),
                                    "Go to file",
                                    Some(SharedString::from(format!("{mod_key} + P"))),
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        this.activate_group(id, cx);
                                        if let Some(tab) =
                                            this.model.group_mut(id).and_then(|g| g.active_mut())
                                        {
                                            tab.mode = ViewMode::default_editing();
                                        }
                                        this.open_quick_switcher(window, cx);
                                    },
                                )),
                                theme,
                            )
                            .into_any_element(),
                            _ if tab.path.is_none()
                                && !matches!(
                                    tab.mode,
                                    ViewMode::Graph | ViewMode::Search | ViewMode::Terminal
                                ) =>
                            {
                                let actions = vec![
                                    tft_app::ui::workspace_empty_action(
                                        format!("web-empty-new-note-{group_id}"),
                                        "New note",
                                        Some(SharedString::from(format!("{mod_key} + N"))),
                                        theme,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.activate_group(id, cx);
                                        cx.emit(WebWorkspaceEvent::FileOperationRequested(
                                            FileOperationRequest::CreateNote {
                                                parent: String::new(),
                                            },
                                        ));
                                    }))
                                    .into_any_element(),
                                    tft_app::ui::workspace_empty_action(
                                        format!("web-empty-new-canvas-{group_id}"),
                                        "New canvas",
                                        None,
                                        theme,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.activate_group(id, cx);
                                        cx.emit(WebWorkspaceEvent::CreateCanvasRequested {
                                            parent: String::new(),
                                        });
                                    }))
                                    .into_any_element(),
                                    tft_app::ui::workspace_empty_action(
                                        format!("web-empty-go-to-file-{group_id}"),
                                        "Go to file",
                                        Some(SharedString::from(format!("{mod_key} + P"))),
                                        theme,
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.activate_group(id, cx);
                                        this.open_quick_switcher(window, cx);
                                    }))
                                    .into_any_element(),
                                ];
                                tft_app::ui::workspace_empty_tab(theme)
                                    .child(tft_app::ui::workspace_empty_action_list(actions))
                                    .into_any_element()
                            }
                            ViewMode::Reading => self
                                .group_views
                                .get(group_id)
                                .map(|views| views.reading.clone().into_any_element())
                                .unwrap_or_else(|| div().into_any_element()),
                            _ => self
                                .group_views
                                .get(group_id)
                                .map(|views| views.editor.clone().into_any_element())
                                .unwrap_or_else(|| div().into_any_element()),
                        }
                    }
                } else {
                    div().into_any_element()
                };
                let drop_zone = self
                    .tab_drop_zone
                    .filter(|(group, _)| *group == id)
                    .map(|(_, zone)| zone);
                let content = div()
                    .id(format!("web-group-content-{group_id}"))
                    .relative()
                    .size_full()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .when(!active, |pane| {
                        pane.capture_any_mouse_down(cx.listener(move |this, _, _, cx| {
                            this.activate_group(id, cx);
                        }))
                    })
                    .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                        let keystroke = &event.keystroke;
                        if keystroke.key == "\\"
                            && (keystroke.modifiers.platform || keystroke.modifiers.control)
                        {
                            this.toggle_left_dock(cx);
                            cx.stop_propagation();
                        }
                    }))
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<TabReorderDrag>, _, cx| {
                            this.tab_drag_over_group(id, event.bounds, event.event.position, cx);
                        },
                    ))
                    .on_drop(cx.listener(move |this, drag: &TabReorderDrag, window, cx| {
                        this.drop_tab_on_group(drag, id, window, cx);
                    }))
                    .when_some(drop_zone, |pane, zone| {
                        pane.child(tft_app::ui::workspace_drop_zone_overlay(zone, theme))
                    })
                    .child(content)
                    .into_any_element();
                if self.model.groups.len() > 1 {
                    div()
                        .id(format!("web-group-pane-{group_id}"))
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_w_0()
                        .min_h_0()
                        .overflow_hidden()
                        .child(self.render_group_chrome(*group_id, theme, cx))
                        .child(content)
                        .into_any_element()
                } else {
                    content
                }
            }
            Layout::Split {
                direction,
                children,
                node,
            } => {
                let id = SharedString::from(format!("web-layout-split-{path:?}"));
                let split_path = path.clone();
                let saved_dimensions = node
                    .get("dimensions")
                    .and_then(serde_json::Value::as_array)
                    .filter(|values| values.len() == children.len())
                    .map(|values| {
                        values
                            .iter()
                            .map(|v| v.as_f64().unwrap_or(1.0).max(0.01))
                            .collect::<Vec<_>>()
                    });
                let drag_path = split_path.clone();
                let child_count = children.len();
                let split_direction = *direction;
                let mut container = tft_app::ui::workspace_split_container(id, *direction)
                    .on_drag_move(cx.listener(
                        move |this, event: &DragMoveEvent<SplitResizeDrag>, _, cx| {
                            let drag = event.drag(cx).clone();
                            if drag.path != drag_path || drag.before + 1 >= child_count {
                                return;
                            }
                            let horizontal = split_direction == SplitDirection::Vertical;
                            let (origin, size, position) = if horizontal {
                                (
                                    event.bounds.origin.x,
                                    event.bounds.size.width,
                                    event.event.position.x,
                                )
                            } else {
                                (
                                    event.bounds.origin.y,
                                    event.bounds.size.height,
                                    event.event.position.y,
                                )
                            };
                            let Some(relative) = tft_app::normalized_split_position(
                                f32::from(origin) as f64,
                                f32::from(size) as f64,
                                f32::from(position) as f64,
                            ) else {
                                return;
                            };
                            // The model owns the normalized child sizes; the
                            // drag payload supplies only pointer geometry.
                            if !this
                                .model
                                .resize_split_at(&drag.path, drag.before, relative)
                            {
                                return;
                            }
                            this.split_dragging = Some((drag.path, drag.before));
                            cx.notify();
                        },
                    ))
                    .on_drop(cx.listener(|this, _: &SplitResizeDrag, _, cx| {
                        this.split_dragging = None;
                        this.emit_workspace_state(cx);
                        cx.notify();
                    }));
                for (index, child) in children.iter().enumerate() {
                    path.push(index);
                    let content = self.render_layout_content(child, path, mod_key, theme, cx);
                    path.pop();
                    let grow = saved_dimensions
                        .as_ref()
                        .map(|values| values[index] as f32)
                        .unwrap_or(1.0);
                    let mut cell = tft_app::ui::workspace_split_cell(*direction, index > 0, theme)
                        .flex_basis(px(0.))
                        .child(content);
                    cell.style().flex_grow = Some(grow.max(0.01));
                    if index > 0 {
                        let before = index - 1;
                        let drag = SplitResizeDrag {
                            path: split_path.clone(),
                            before,
                        };
                        let dragging = self
                            .split_dragging
                            .as_ref()
                            .is_some_and(|(p, i)| p == &split_path && *i == before);
                        let handle =
                            tft_app::ui::workspace_split_divider(*direction, dragging, theme)
                                .id(("web-split-divider", index as u64))
                                .on_drag(drag, |_, _, _, cx| cx.new(|_| EmptyDragPreview));
                        cell = cell.child(handle);
                    }
                    container = container.child(cell);
                }
                container.into_any_element()
            }
        }
    }

}
