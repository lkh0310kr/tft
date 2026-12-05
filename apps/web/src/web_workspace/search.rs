use super::*;
use tft_app::PaneKind;

impl WebWorkspace {
    pub(super) fn rerun_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search_input.read(cx).text().trim().to_owned();
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        self.search_hits.clear();
        self.search_toggled_paths.clear();
        self.selected_search_hit = None;
        self.selected_search_match = None;
        self.search_error = None;
        if query.is_empty() {
            cx.notify();
            self.publish_test_state();
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            this.update(cx, |this, cx| {
                if this.search_generation == generation {
                    this.run_search(cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    pub(super) fn fold_selected_search_hit(
        &mut self,
        collapse: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(index) = self.selected_search_hit else {
            return false;
        };
        let Some(hit) = self.search_hits.get(index) else {
            return false;
        };
        let path = hit.path.clone();
        let is_collapsed = self.search_collapse_all ^ self.search_toggled_paths.contains(&path);
        if self.selected_search_match.is_some() {
            self.selected_search_match = None;
            self.scroll_search_selection(self.search_row_index(index, None).unwrap_or(0), cx);
        }
        if is_collapsed != collapse {
            if !self.search_toggled_paths.remove(&path) {
                self.search_toggled_paths.insert(path);
            }
            cx.notify();
        }
        true
    }

    pub(super) fn search_keyboard_rows(&self) -> Vec<(usize, Option<usize>)> {
        let mut rows = Vec::new();
        for (hit_index, hit) in self.search_hits.iter().enumerate() {
            rows.push((hit_index, None));
            let collapsed =
                self.search_collapse_all ^ self.search_toggled_paths.contains(&hit.path);
            if !collapsed {
                rows.extend((0..hit.snippets.len()).map(|snippet| (hit_index, Some(snippet))));
            }
        }
        rows
    }

    pub(super) fn search_row_index(&self, hit: usize, snippet: Option<usize>) -> Option<usize> {
        self.search_keyboard_rows()
            .iter()
            .position(|row| *row == (hit, snippet))
    }

    pub(super) fn move_search_focus(&mut self, delta: isize, cx: &mut Context<Self>) {
        let rows = self.search_keyboard_rows();
        let current = self.selected_search_hit.and_then(|hit| {
            let snippet = self
                .selected_search_match
                .filter(|(selected_hit, _)| *selected_hit == hit)
                .map(|(_, snippet)| snippet);
            self.search_row_index(hit, snippet)
        });
        let next = tft_app::selection_step(current, rows.len(), delta, false);
        if let Some(row) = next.and_then(|index| rows.get(index).copied()) {
            self.selected_search_hit = Some(row.0);
            self.selected_search_match = row.1.map(|snippet| (row.0, snippet));
            if let Some(index) = self.search_row_index(row.0, row.1) {
                self.scroll_search_selection(index, cx);
            }
        } else {
            self.selected_search_hit = None;
            self.selected_search_match = None;
        }
        cx.notify();
        self.publish_test_state();
    }

    pub(super) fn search_scroll_handle(&self, group_id: Option<u64>) -> gpui::ScrollHandle {
        self.search_scroll_handles
            .borrow_mut()
            .entry(group_id)
            .or_default()
            .clone()
    }

    pub(super) fn scroll_search_selection(&self, index: usize, cx: &App) {
        let query_is_empty = self.search_input.read(cx).text().trim().is_empty();
        let show_no_results =
            !query_is_empty && self.search_hits.is_empty() && self.search_error.is_none();
        let show_explanation = self.search_explain && !query_is_empty;
        let show_result_header = !query_is_empty && !self.search_hits.is_empty();
        let preceding_items = usize::from(self.search_error.is_some())
            + usize::from(query_is_empty)
            + usize::from(show_no_results)
            + usize::from(show_explanation)
            + usize::from(show_result_header);
        for handle in self.search_scroll_handles.borrow().values() {
            handle.scroll_to_item(preceding_items + index);
        }
    }

    pub(super) fn capture_search_left(
        &mut self,
        _: &tft_shared_ui::text_input::Left,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fold_selected_search_hit(true, cx) {
            cx.stop_propagation();
        }
    }

    pub(super) fn capture_search_right(
        &mut self,
        _: &tft_shared_ui::text_input::Right,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.fold_selected_search_hit(false, cx) {
            cx.stop_propagation();
        }
    }

    fn refresh_search_explanation(&mut self, cx: &mut App) {
        if !self.search_explain {
            self.search_explanation = None;
            return;
        }
        let query = self.search_input.read(cx).text().trim().to_owned();
        if query.is_empty() {
            self.search_explanation = None;
            return;
        }
        let parsed = tft_search::parse(&query);
        let parsed = if self.search_matching_case {
            tft_search::Query::CaseSensitive(Box::new(parsed))
        } else {
            parsed
        };
        self.search_explanation = Some(parsed.explain());
    }

    pub(super) fn run_search(&mut self, cx: &mut Context<Self>) {
        let active_node = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.node);
        self.store_editor_text(active_node, cx);
        let query = self.search_input.read(cx).text().trim().to_owned();
        let query_tree = tft_search::parse(&query);
        let query_tree = if self.search_matching_case {
            tft_search::Query::CaseSensitive(Box::new(query_tree))
        } else {
            query_tree
        };
        let explanation = self.search_explain.then(|| query_tree.explain());
        let search = match tft_search::Search::from_query(query_tree) {
            Ok(search) => search,
            Err(error) => {
                self.search_error = Some(error.to_string());
                self.search_explanation = None;
                cx.notify();
                self.publish_test_state();
                return;
            }
        };
        self.search_explanation = explanation;
        if search.is_empty() {
            cx.notify();
            self.publish_test_state();
            return;
        }
        for file in &self.search_documents {
            if self.excluded.is_excluded(&file.path) {
                continue;
            }
            let contents = file.contents.as_str();
            let inputs = tft_search::inputs(&file.metadata, contents);
            let search_file = tft_search::SearchFile {
                path: &file.path,
                content: contents,
                tags: &inputs.tags,
                frontmatter: file.metadata.frontmatter.as_ref(),
                blocks: &inputs.blocks,
                sections: &inputs.sections,
                tasks: &inputs.tasks,
            };
            let Some(matches) = search.matches(&search_file) else {
                continue;
            };
            let name = file
                .path
                .rsplit('/')
                .next()
                .unwrap_or(&file.path)
                .trim_end_matches(".md")
                .to_owned();
            let name_ranges = matches
                .name
                .into_iter()
                .filter(|range| range.start <= range.end && range.end <= name.len())
                .collect::<Vec<_>>();
            let snippets = tft_search::match_lines(contents, &matches.content);
            let match_count = snippets.len() + usize::from(!name_ranges.is_empty());
            self.search_hits.push(SearchHit {
                node: file.node,
                path: file.path.clone(),
                name,
                name_ranges,
                snippets,
                hits: matches.content,
                contents: file.contents.clone(),
                match_count,
                mtime: file.mtime,
                ctime: file.ctime,
            });
        }
        sort_web_search_hits(&mut self.search_hits, self.search_sort);
        cx.notify();
        self.publish_test_state();
    }

    pub(super) fn show_search(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let existing = self.model.active().and_then(|group| {
            group
                .tabs
                .iter()
                .position(|tab| tab.mode == PaneKind::SEARCH)
        });
        if let Some(index) = existing {
            self.activate_tab(index, window, cx);
        } else {
            let active_node = self
                .model
                .active()
                .and_then(|group| group.active())
                .and_then(|tab| tab.node);
            self.store_editor_text(active_node, cx);
            if self.model.new_tab(PaneKind::SEARCH).is_none() {
                return;
            }
            self.active_editor().update(cx, |editor, cx| {
                editor.set_text(String::new(), String::new(), cx)
            });
        }
        self.search_input
            .update(cx, |input, cx| input.set_text(query, cx));
        let focus = self.search_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn render_search_controls(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let active = self.search_matching_case;
        let settings_open = self.search_settings_open;
        let mut active_bg = theme.tokens.interactive_accent;
        active_bg.a = 0.1;
        let mut controls = div()
            .relative()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(2.))
            .child(
                div()
                    .id("web-search-match-case")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(active, |element| element.bg(active_bg))
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .text_size(px(12.))
                    .text_color(if active {
                        theme.tokens.interactive_accent
                    } else {
                        theme.tokens.text_muted
                    })
                    .child("Aa")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_matching_case = !this.search_matching_case;
                        this.rerun_search(cx);
                    })),
            )
            .child(
                div()
                    .id("web-search-settings")
                    .w(px(28.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .when(settings_open, |element| {
                        element.bg(theme.tokens.background_modifier_hover)
                    })
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .text_color(theme.tokens.text_muted)
                    .child(tft_shared_ui::assets::icon(
                        "sliders-horizontal",
                        15.,
                        theme.tokens.text_muted,
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.search_settings_open = !this.search_settings_open;
                        cx.notify();
                    })),
            );
        if settings_open {
            let rows = [
                ("Collapse results", self.search_collapse_all, 0usize),
                ("Show more context", self.search_extra_context, 1),
                ("Explain search terms", self.search_explain, 2),
            ];
            controls = controls.child(
                tft_shared_ui::ui::menu("web-search-settings-menu", theme)
                    .absolute()
                    .top(px(32.))
                    .right(px(0.))
                    .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                        this.search_settings_open = false;
                        cx.notify();
                    }))
                    .children(rows.into_iter().enumerate().map(
                        |(index, (label, checked, setting))| {
                            tft_shared_ui::ui::menu_item(
                                "web-search-setting",
                                index,
                                None,
                                label,
                                checked,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    match setting {
                                        0 => {
                                            this.search_collapse_all = !this.search_collapse_all;
                                            this.search_toggled_paths.clear();
                                            if this.search_collapse_all {
                                                this.selected_search_match = None;
                                            }
                                        }
                                        1 => this.search_extra_context = !this.search_extra_context,
                                        _ => {
                                            this.search_explain = !this.search_explain;
                                            this.refresh_search_explanation(cx);
                                        }
                                    }
                                    this.search_settings_open = false;
                                    cx.notify();
                                },
                            ))
                        },
                    )),
            );
        }
        controls.into_any_element()
    }

    pub(super) fn render_search_results(
        &self,
        id: impl Into<gpui::ElementId>,
        group_id: Option<u64>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let tokens = &theme.tokens;
        let scroll_handle = self.search_scroll_handle(group_id);
        let query = self.search_input.read(cx).text().trim().to_owned();
        let query_is_empty = query.is_empty();
        let explanation = if query_is_empty {
            None
        } else {
            self.search_explanation.clone()
        };
        let error = self.search_error.clone();
        let selected = self.selected_search_hit;
        let selected_match = self.selected_search_match;
        let hits = self.search_hits.clone();
        let result_count = hits.iter().map(|hit| hit.match_count).sum::<usize>();
        let sort = self.search_sort;
        let sort_menu_open = self.search_sort_menu_open;
        let collapse_all = self.search_collapse_all;
        let extra_context = self.search_extra_context;
        let show_no_results = !query_is_empty && hits.is_empty() && error.is_none();
        div()
            .id(id)
            .size_full()
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&scroll_handle)
            .when_some(error, |container, error| {
                container.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(tokens.text_muted)
                        .child(error),
                )
            })
            .when(query_is_empty, |container| {
                container.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(tokens.text_muted)
                        .child("Type to search this Vault."),
                )
            })
            .when(show_no_results, |container| {
                container.child(
                    div()
                        .px_3()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(tokens.text_muted)
                        .child("No matching notes."),
                )
            })
            .when_some(explanation, |container, explanation| {
                container.child(
                    div()
                        .flex_shrink_0()
                        .px_3()
                        .py_2()
                        .text_size(px(11.))
                        .text_color(tokens.text_muted)
                        .child(explanation),
                )
            })
            .when(!query_is_empty && !hits.is_empty(), |container| {
                let menu = sort_menu_open.then(|| {
                    let mut menu = tft_shared_ui::ui::menu("web-search-sort-menu", theme)
                        .absolute()
                        .top(px(32.))
                        .right(px(8.))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.search_sort_menu_open = false;
                            cx.notify();
                        }));
                    for (index, order) in SortOrder::ALL.into_iter().enumerate() {
                        if index > 0 && index % 2 == 0 {
                            menu = menu.child(tft_shared_ui::ui::file_tree_sort_separator(theme));
                        }
                        menu = menu.child(
                            tft_shared_ui::ui::file_tree_sort_item(
                                "web-search-sort-option",
                                index,
                                tft_shared_ui::design::sort_order_label(order),
                                order == sort,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    let focused_path = this
                                        .selected_search_hit
                                        .and_then(|index| this.search_hits.get(index))
                                        .map(|hit| hit.path.clone());
                                    let focused_offset =
                                        this.selected_search_match.and_then(|(hit, snippet)| {
                                            this.search_hits
                                                .get(hit)?
                                                .snippets
                                                .get(snippet)
                                                .map(|line| line.offset)
                                        });
                                    this.search_sort = order;
                                    sort_web_search_hits(&mut this.search_hits, order);
                                    if let Some(path) = focused_path {
                                        this.selected_search_hit = this
                                            .search_hits
                                            .iter()
                                            .position(|hit| hit.path == path);
                                        this.selected_search_match = this
                                            .selected_search_hit
                                            .zip(focused_offset)
                                            .and_then(|(hit, offset)| {
                                                this.search_hits[hit]
                                                    .snippets
                                                    .iter()
                                                    .position(|line| line.offset == offset)
                                                    .map(|snippet| (hit, snippet))
                                            });
                                    }
                                    this.search_sort_menu_open = false;
                                    cx.notify();
                                },
                            )),
                        );
                    }
                    menu.into_any_element()
                });
                container.child(
                    div()
                        .relative()
                        .h(px(32.))
                        .flex_shrink_0()
                        .px_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .border_b_1()
                        .border_color(tokens.background_modifier_border)
                        .text_size(px(11.))
                        .text_color(tokens.text_muted)
                        .child(format!("{result_count} matches in {} files", hits.len()))
                        .child(
                            div().flex().items_center().gap(px(4.)).children([
                                div()
                                    .id("web-search-collapse-all")
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(tokens.background_modifier_hover))
                                    .child(if collapse_all {
                                        "Expand all"
                                    } else {
                                        "Collapse all"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_collapse_all = !this.search_collapse_all;
                                        this.search_toggled_paths.clear();
                                        if this.search_collapse_all {
                                            this.selected_search_match = None;
                                        }
                                        cx.notify();
                                    })),
                                div()
                                    .id("web-search-sort")
                                    .px_2()
                                    .py_1()
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|style| style.bg(tokens.background_modifier_hover))
                                    .text_color(tokens.text_normal)
                                    .child(tft_shared_ui::design::sort_order_label(sort))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_sort_menu_open = !this.search_sort_menu_open;
                                        cx.notify();
                                    })),
                            ]),
                        )
                        .children(menu),
                )
            })
            .children(hits.into_iter().enumerate().map(|(index, hit)| {
                let node = hit.node;
                let path = hit.path.clone();
                let toggled = self.search_toggled_paths.contains(&path);
                let collapsed = self.search_collapse_all ^ toggled;
                let name = StyledText::new(SharedString::from(hit.name.clone())).with_highlights(
                    hit.name_ranges
                        .iter()
                        .map(|range| {
                            (
                                range.clone(),
                                HighlightStyle {
                                    background_color: Some(tokens.highlight_background),
                                    ..HighlightStyle::default()
                                },
                            )
                        })
                        .collect::<Vec<_>>(),
                );
                let title_path = path.clone();
                let context_path = path.clone();
                tft_shared_ui::ui::file_tree_row(
                    SharedString::from(format!("search-{}", hit.path)),
                    0,
                    Some(index) == selected
                        && selected_match.is_none_or(|(hit_index, _)| hit_index != index),
                    false,
                    false,
                    theme,
                )
                .h_auto()
                .items_start()
                .py_1()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.selected_search_hit = Some(index);
                    this.selected_search_match = None;
                    if !this.search_toggled_paths.remove(&title_path) {
                        this.search_toggled_paths.insert(title_path.clone());
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.file_tree_context_menu = Some(FileTreeContextMenu {
                            position: event.position,
                            node: Some(node),
                            key: context_path.clone(),
                            path: context_path.clone(),
                            is_folder: false,
                        });
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(name)
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(tokens.text_faint)
                                        .child(hit.match_count.to_string()),
                                ),
                        )
                        .when(!collapsed, |content| {
                            content.children(hit.snippets.into_iter().enumerate().map(
                                |(snippet_index, line)| {
                                    let line = if extra_context {
                                        tft_search::context_window(
                                            &hit.contents,
                                            line.offset,
                                            1,
                                            1,
                                            &hit.hits,
                                        )
                                    } else {
                                        line
                                    };
                                    let offset = line.offset;
                                    let snippet_node = node;
                                    let snippet_path = path.clone();
                                    let text = StyledText::new(SharedString::from(line.snippet))
                                        .with_highlights(
                                            line.ranges
                                                .iter()
                                                .map(|range| {
                                                    (
                                                        range.clone(),
                                                        HighlightStyle {
                                                            background_color: Some(
                                                                tokens.highlight_background,
                                                            ),
                                                            color: Some(tokens.text_normal),
                                                            ..HighlightStyle::default()
                                                        },
                                                    )
                                                })
                                                .collect::<Vec<_>>(),
                                        );
                                    div()
                                        .id(SharedString::from(format!(
                                            "web-search-match-{index}-{offset}"
                                        )))
                                        .mt_1()
                                        .text_size(px(11.))
                                        .text_color(tokens.text_muted)
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .cursor_pointer()
                                        .when(
                                            selected_match == Some((index, snippet_index)),
                                            |row| row.bg(tokens.background_modifier_hover),
                                        )
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.selected_search_hit = Some(index);
                                            this.selected_search_match =
                                                Some((index, snippet_index));
                                            this.pending_search_open = Some((index, Some(offset)));
                                            if let Some(group_id) = group_id {
                                                this.activate_group(group_id, cx);
                                            }
                                            cx.notify();
                                        }))
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, event: &MouseDownEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    this.file_tree_context_menu =
                                                        Some(FileTreeContextMenu {
                                                            position: event.position,
                                                            node: Some(snippet_node),
                                                            key: snippet_path.clone(),
                                                            path: snippet_path.clone(),
                                                            is_folder: false,
                                                        });
                                                    cx.notify();
                                                },
                                            ),
                                        )
                                        .child(text)
                                },
                            ))
                        }),
                )
            }))
            .into_any_element()
    }

    pub(super) fn upsert_search_document(&mut self, node: NodeId, path: String, contents: String) {
        let contents = Arc::new(contents);
        let metadata = tft_cache::index_markdown(&contents);
        let (mtime, ctime) = self
            .search_documents
            .iter()
            .find(|existing| existing.node == node)
            .map(|existing| (existing.mtime, existing.ctime))
            .unwrap_or_default();
        let document = SearchDocument {
            node,
            mtime,
            ctime,
            path,
            contents,
            metadata,
        };
        if let Some(existing) = self
            .search_documents
            .iter_mut()
            .find(|existing| existing.node == node)
        {
            *existing = document;
        } else {
            self.search_documents.push(document);
            self.search_documents
                .sort_by(|a, b| tft_search::natural_cmp(&a.path, &b.path));
        }
    }
}
