use super::*;

impl WebWorkspace {
    pub(super) fn render_drive_preview_notice(
        &self,
        group_id: u64,
        node: NodeId,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let kind = self
            .vault
            .node(node)
            .and_then(|node| match &node.kind {
                NodeKind::File(meta) => Some(meta.kind),
                NodeKind::Folder => None,
            })
            .unwrap_or(tft_formats::FileKind::Other);
        if kind == tft_formats::FileKind::Image {
            if let Some(url) = self.media_previews.get(&node) {
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        img(SharedUri::from(url.clone()))
                            .max_w_full()
                            .max_h_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element();
            }
        }
        if kind == tft_formats::FileKind::Audio {
            if let Some(url) = self.media_previews.get(&node) {
                let player_id = format!("tft-web-audio-{}", node.0);
                let state = serde_json::from_str::<serde_json::Value>(&tft_drive_web::audio_state(
                    &player_id,
                ))
                .unwrap_or_default();
                let playing = state
                    .get("playing")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let muted = state
                    .get("muted")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let position = state
                    .get("position")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let duration = state
                    .get("duration")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let error = state
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .filter(|error| !error.is_empty())
                    .map(str::to_owned);
                let fraction = if duration > 0.0 {
                    (position / duration).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let audio_url = url.clone();
                let play_player_id = player_id.clone();
                let control = div()
                    .id(format!("web-audio-toggle-{}", node.0))
                    .w(px(40.))
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(20.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = tft_drive_web::toggle_audio(&play_player_id, &audio_url);
                        this.start_audio_tick(node, cx);
                        cx.notify();
                    }))
                    .child(tft_shared_ui::foundation::assets::icon(
                        if playing { "pause" } else { "play" },
                        18.,
                        theme.tokens.text_normal,
                    ));
                let audio_url = url.clone();
                let mute_player_id = player_id.clone();
                let mute = div()
                    .id(format!("web-audio-mute-{}", node.0))
                    .w(px(32.))
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let _ = tft_drive_web::toggle_audio_mute(&mute_player_id, &audio_url);
                        cx.notify();
                    }))
                    .child(tft_shared_ui::foundation::assets::icon(
                        if muted { "volume-x" } else { "volume-2" },
                        16.,
                        theme.tokens.text_normal,
                    ));
                let track_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>> =
                    std::rc::Rc::new(std::cell::Cell::new(None));
                let seek_to = {
                    let player_id = player_id.clone();
                    let bounds = track_bounds.clone();
                    move |x: Pixels| {
                        if duration <= 0.0 {
                            return;
                        }
                        if let Some(bounds) = bounds.get() {
                            let width = f32::from(bounds.size.width);
                            if width > 0.0 {
                                let fraction =
                                    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0);
                                tft_drive_web::seek_audio(
                                    &player_id,
                                    duration * f64::from(fraction),
                                );
                            }
                        }
                    }
                };
                let seek_down = seek_to.clone();
                let seek_bar = div()
                    .id(format!("web-audio-seek-{}", node.0))
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        seek_down(event.position.x);
                    })
                    .on_mouse_move(move |event: &MouseMoveEvent, _, _| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            seek_to(event.position.x);
                        }
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(theme.tokens.text_muted.opacity(0.45))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(relative(fraction as f32))
                                    .rounded(px(2.))
                                    .bg(theme.tokens.text_normal),
                            )
                            .child({
                                let stored_bounds = track_bounds.clone();
                                canvas(
                                    move |bounds, _, _| stored_bounds.set(Some(bounds)),
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full()
                            }),
                    );
                return div()
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(24.))
                    .child(
                        div()
                            .w(px(420.))
                            .max_w_full()
                            .p(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_secondary)
                            .child(control)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(theme.base_font_size))
                                            .text_color(theme.tokens.text_normal)
                                            .child("Audio"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(theme.base_font_size * 0.85))
                                            .text_color(theme.tokens.text_muted)
                                            .child(clock(position)),
                                    )
                                    .child(seek_bar)
                                    .children(error.map(|error| {
                                        div()
                                            .text_size(px(theme.base_font_size * 0.85))
                                            .text_color(theme.tokens.background_modifier_error)
                                            .child(error)
                                    })),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(78.))
                                    .text_right()
                                    .text_size(px(theme.base_font_size * 0.85))
                                    .text_color(theme.tokens.text_muted)
                                    .child(clock(duration)),
                            )
                            .child(mute),
                    )
                    .into_any_element();
            }
        }
        if kind == tft_formats::FileKind::Canvas {
            if let Some(scene) = self.canvas_scenes.get(&node) {
                let Some(minimap) = tft_canvas::minimap::Minimap::of(&scene.canvas) else {
                    return tft_shared_ui::specific::workspace::workspace_notice(
                        "Empty canvas",
                        "Add a text card to start building this board.",
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-empty-{group_id}"),
                            "Add text card",
                            None,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_canvas_text(node, cx);
                        })),
                        theme,
                    )
                    .into_any_element();
                };
                let scale_dims = (1000.0, 700.0);
                let (fit_scale, mut offset) = minimap.fit(scale_dims.0, scale_dims.1);
                let viewport = self
                    .canvas_viewports
                    .get(&node)
                    .copied()
                    .unwrap_or_default();
                let zoom = f64::from(viewport.zoom.clamp(0.25, 4.0));
                let (pan_x, pan_y) = viewport.pan;
                let center_x = scale_dims.0 * 0.5;
                let center_y = scale_dims.1 * 0.5;
                let scale = fit_scale * zoom;
                offset.x = center_x + (offset.x - center_x) * zoom + f64::from(pan_x);
                offset.y = center_y + (offset.y - center_y) * zoom + f64::from(pan_y);
                let mut canvas_layer = div()
                    .id(format!("web-canvas-board-{group_id}"))
                    .relative()
                    .w(px(scale_dims.0 as f32))
                    .h(px(scale_dims.1 as f32))
                    .bg(theme.tokens.background_primary)
                    .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            this.move_canvas_pointer(event.position, cx);
                        }
                    }))
                    .on_mouse_up(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| this.finish_canvas_drag(cx)),
                    )
                    .on_scroll_wheel(cx.listener(move |this, event: &ScrollWheelEvent, _, cx| {
                        let zoom_in = match event.delta {
                            gpui::ScrollDelta::Pixels(delta) => delta.y > px(0.),
                            gpui::ScrollDelta::Lines(delta) => delta.y > 0.0,
                        };
                        this.zoom_canvas(node, zoom_in, cx);
                        cx.stop_propagation();
                    }));
                let canvas_edges = minimap.edges.clone();
                let canvas_view = minimap.view;
                let canvas_edge_width = (minimap.edge_width * scale) as f32;
                let edge_color = theme.tokens.background_modifier_border_hover;
                let canvas_origin_prepaint = self.canvas_origin.clone();
                let canvas_origin = self.canvas_origin.clone();
                let edge_hit_scale = scale;
                canvas_layer = canvas_layer.child(
                    div()
                        .absolute()
                        .size_full()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                let (origin_x, origin_y) = canvas_origin.get();
                                let local_x = event.position.x.as_f32() - origin_x;
                                let local_y = event.position.y.as_f32() - origin_y;
                                let at = tft_canvas::Point::new(
                                    canvas_view.x + (local_x as f64 - offset.x) / edge_hit_scale,
                                    canvas_view.y + (local_y as f64 - offset.y) / edge_hit_scale,
                                );
                                if this.canvas_card_editor.is_some() {
                                    this.close_canvas_card_editor(window, cx);
                                    if this.canvas_saving.contains(&node) {
                                        return;
                                    }
                                }
                                if let Some(scene) = this.canvas_scenes.get_mut(&node) {
                                    if let Some(edge_ix) = tft_canvas::hit_edge(
                                        &scene.canvas,
                                        at,
                                        8.0 / edge_hit_scale,
                                    ) {
                                        let edge_id = scene.canvas.edges[edge_ix].id.clone();
                                        scene.selection =
                                            tft_canvas::Selection::only_edge(&edge_id);
                                        this.canvas_background_drag = None;
                                    } else {
                                        scene.selection.clear();
                                        this.canvas_background_drag = Some((node, event.position));
                                    }
                                }
                                cx.notify();
                            }),
                        )
                        .child(
                            canvas(
                                move |bounds, window, _| {
                                    canvas_origin_prepaint
                                        .set((bounds.origin.x.as_f32(), bounds.origin.y.as_f32()));
                                    window.insert_hitbox(bounds, HitboxBehavior::Normal)
                                },
                                move |bounds, _, window, _| {
                                    let to_screen =
                                        |x: f64, y: f64| {
                                            point(
                                                bounds.origin.x
                                                    + px((offset.x + (x - canvas_view.x) * scale)
                                                        as f32),
                                                bounds.origin.y
                                                    + px((offset.y + (y - canvas_view.y) * scale)
                                                        as f32),
                                            )
                                        };
                                    let mut path =
                                        PathBuilder::stroke(px(canvas_edge_width.max(1.0)));
                                    for edge in &canvas_edges {
                                        path.move_to(to_screen(edge.from.x, edge.from.y));
                                        path.cubic_bezier_to(
                                            to_screen(edge.to.x, edge.to.y),
                                            to_screen(edge.c1.x, edge.c1.y),
                                            to_screen(edge.c2.x, edge.c2.y),
                                        );
                                    }
                                    if let Ok(path) = path.build() {
                                        window.paint_path(path, edge_color);
                                    }
                                },
                            )
                            .absolute()
                            .size_full(),
                        ),
                );
                for canvas_node in &scene.canvas.nodes {
                    let rect = tft_canvas::Rect::of(canvas_node);
                    let left = offset.x + (rect.x - minimap.view.x) * scale;
                    let top = offset.y + (rect.y - minimap.view.y) * scale;
                    let width = rect.width * scale;
                    let height = rect.height * scale;
                    let id = canvas_node.id.clone();
                    let selected = scene.selection.nodes.contains(&id);
                    let resize_handles = if selected {
                        tft_canvas::Handle::ALL
                            .into_iter()
                            .map(|handle| {
                                let handle_position = handle
                                    .position(&tft_canvas::Rect::new(0.0, 0.0, width, height));
                                let resize_id = id.clone();
                                div()
                                    .id(format!(
                                        "web-canvas-resize-{group_id}-{resize_id}-{handle:?}"
                                    ))
                                    .absolute()
                                    .left(px((handle_position.x as f32 - 6.0).max(0.0)))
                                    .top(px((handle_position.y as f32 - 6.0).max(0.0)))
                                    .size(px(12.))
                                    .rounded(px(2.))
                                    .border_1()
                                    .border_color(theme.tokens.background_primary)
                                    .bg(theme.tokens.interactive_accent)
                                    .cursor_pointer()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |this, event: &MouseDownEvent, window, cx| {
                                                cx.stop_propagation();
                                                this.begin_canvas_resize(
                                                    node,
                                                    resize_id.clone(),
                                                    handle,
                                                    event.position,
                                                    scale,
                                                    window,
                                                    cx,
                                                );
                                            },
                                        ),
                                    )
                            })
                            .collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    };
                    let card_is_text = canvas_node.kind == tft_formats::canvas::NodeType::Text;
                    let card_id_for_click = id.clone();
                    let text = match canvas_node.kind {
                        tft_formats::canvas::NodeType::Text => {
                            canvas_node.text.clone().unwrap_or_default()
                        }
                        tft_formats::canvas::NodeType::File => canvas_node
                            .file
                            .as_deref()
                            .and_then(|file| file.rsplit('/').next())
                            .unwrap_or("File")
                            .to_owned(),
                        tft_formats::canvas::NodeType::Link => {
                            canvas_node.url.clone().unwrap_or_default()
                        }
                        tft_formats::canvas::NodeType::Group => canvas_node
                            .label
                            .clone()
                            .unwrap_or_else(|| "Group".to_owned()),
                    };
                    canvas_layer = canvas_layer.child(
                        div()
                            .id(format!("web-canvas-card-{group_id}-{id}"))
                            .absolute()
                            .left(px(left as f32))
                            .top(px(top as f32))
                            .w(px(width as f32))
                            .h(px(height as f32))
                            .px(px(10.))
                            .py(px(8.))
                            .overflow_hidden()
                            .rounded(px(8.))
                            .border_1()
                            .border_color(if selected {
                                theme.tokens.interactive_accent
                            } else {
                                theme.tokens.background_modifier_border
                            })
                            .bg(theme.tokens.background_secondary.opacity(
                                if matches!(canvas_node.kind, tft_formats::canvas::NodeType::Group)
                                {
                                    0.45
                                } else {
                                    1.0
                                },
                            ))
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    if event.click_count == 2 && card_is_text {
                                        this.edit_canvas_text(
                                            node,
                                            card_id_for_click.clone(),
                                            window,
                                            cx,
                                        );
                                    } else {
                                        this.begin_canvas_drag(
                                            node,
                                            card_id_for_click.clone(),
                                            event.position,
                                            scale,
                                            event.modifiers.shift,
                                            window,
                                            cx,
                                        );
                                    }
                                }),
                            )
                            .children(resize_handles)
                            .child(
                                div()
                                    .max_w_full()
                                    .max_h_full()
                                    .overflow_hidden()
                                    .text_size(px(14.))
                                    .text_color(theme.tokens.text_normal)
                                    .when_some(
                                        self.canvas_card_editor
                                            .as_ref()
                                            .filter(|editor| editor.file == node && editor.id == id)
                                            .map(|editor| editor.editor.clone()),
                                        |content, editor| content.child(editor),
                                    )
                                    .when(
                                        !self.canvas_card_editor.as_ref().is_some_and(|editor| {
                                            editor.file == node && editor.id == id
                                        }),
                                        |content| content.child(text),
                                    ),
                            ),
                    );
                }
                for edge in scene
                    .canvas
                    .edges
                    .iter()
                    .filter(|edge| edge.label.as_deref().is_some_and(|label| !label.is_empty()))
                {
                    let Some(path) = tft_canvas::resolved_edge_path(&scene.canvas, edge) else {
                        continue;
                    };
                    let Some(label) = edge.label.as_deref() else {
                        continue;
                    };
                    let midpoint = path.midpoint();
                    let width = (label.chars().count() as f64 * 8.0 + 16.0).clamp(40.0, 260.0);
                    let left = offset.x + (midpoint.x - minimap.view.x) * scale - width * 0.5;
                    let top = offset.y + (midpoint.y - minimap.view.y) * scale - 12.0;
                    let edge_id = edge.id.clone();
                    canvas_layer = canvas_layer.child(
                        div()
                            .id(format!("web-canvas-edge-label-{group_id}-{edge_id}"))
                            .absolute()
                            .left(px(left.max(0.0) as f32))
                            .top(px(top.max(0.0) as f32))
                            .w(px(width as f32))
                            .h(px(24.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .overflow_hidden()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_primary)
                            .text_size(px(12.))
                            .text_color(theme.tokens.text_normal)
                            .cursor_pointer()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(scene) = this.canvas_scenes.get_mut(&node) {
                                        scene.selection =
                                            tft_canvas::Selection::only_edge(&edge_id);
                                    }
                                    cx.notify();
                                }),
                            )
                            .child(label.to_owned()),
                    );
                }
                let canvas_status = self.canvas_errors.get(&node).cloned().unwrap_or_else(|| {
                    if self.canvas_saving.contains(&node) {
                        "Saving canvas…".to_owned()
                    } else if scene.is_dirty() {
                        "Unsaved canvas changes".to_owned()
                    } else {
                        "Drag cards to move · resize from the selected card corner · changes save automatically".to_owned()
                    }
                });
                let selected_text_card = match scene.selection.nodes.as_slice() {
                    [id] if scene
                        .node(id)
                        .is_some_and(|node| node.kind == tft_formats::canvas::NodeType::Text) =>
                    {
                        Some(id.clone())
                    }
                    _ => None,
                };
                let selected_text_is_editing = selected_text_card.as_ref().is_some_and(|id| {
                    self.canvas_card_editor
                        .as_ref()
                        .is_some_and(|editor| editor.file == node && editor.id == *id)
                });
                let can_group_canvas_selection = scene.selection.nodes.len() > 1;
                let selected_canvas_edge =
                    scene.selection.nodes.is_empty() && scene.selection.edges.len() == 1;
                let selected_canvas_edge_has_label = selected_canvas_edge
                    && scene
                        .selection
                        .edges
                        .first()
                        .and_then(|id| scene.edge(id))
                        .and_then(|edge| edge.label.as_deref())
                        .is_some_and(|label| !label.is_empty());
                let canvas_color_swatches =
                    std::iter::once((tft_canvas::Color::Default, theme.canvas.card_border))
                        .chain((1..=6).filter_map(|preset| {
                            theme
                                .canvas
                                .preset(preset)
                                .map(|color| (tft_canvas::Color::Preset(preset), color))
                        }))
                        .collect::<Vec<_>>();
                let toolbar = div()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-zoom-out-{group_id}"),
                            "Zoom out",
                            None,
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.zoom_canvas(node, false, cx)),
                        ),
                    )
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-zoom-fit-{group_id}"),
                            "Fit",
                            None,
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.reset_canvas_zoom(node, cx)),
                        ),
                    )
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-zoom-in-{group_id}"),
                            "Zoom in",
                            None,
                            theme,
                        )
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.zoom_canvas(node, true, cx)),
                        ),
                    )
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-add-{group_id}"),
                            "Add text card",
                            None,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.add_canvas_text(node, cx);
                        })),
                    )
                    .when(selected_text_card.is_some(), |toolbar| {
                        let card_id = selected_text_card.clone().unwrap_or_default();
                        toolbar.child(
                            tft_shared_ui::specific::workspace::workspace_empty_action(
                                format!("web-canvas-edit-{group_id}"),
                                if selected_text_is_editing {
                                    "Finish editing"
                                } else {
                                    "Edit text"
                                },
                                None,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if this.canvas_card_editor.as_ref().is_some_and(|editor| {
                                        editor.file == node && editor.id == card_id
                                    }) {
                                        this.close_canvas_card_editor(window, cx);
                                    } else {
                                        this.edit_canvas_text(node, card_id.clone(), window, cx);
                                    }
                                },
                            )),
                        )
                    })
                    .when(!scene.selection.is_empty(), |toolbar| {
                        let swatches = div().flex().items_center().gap(px(5.)).pl_2().children(
                            canvas_color_swatches.iter().enumerate().map(
                                |(index, (color, fill))| {
                                    let color = *color;
                                    let fill = *fill;
                                    div()
                                        .id(format!("web-canvas-color-{group_id}-{index}"))
                                        .size(px(18.))
                                        .rounded_full()
                                        .cursor_pointer()
                                        .bg(fill)
                                        .border_2()
                                        .border_color(theme.tokens.background_primary)
                                        .hover(move |style| style.border_color(fill))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_canvas_selection_color(node, color, cx);
                                        }))
                                },
                            ),
                        );
                        toolbar.child(swatches)
                    })
                    .when(can_group_canvas_selection, |toolbar| {
                        toolbar.child(
                            tft_shared_ui::specific::workspace::workspace_empty_action(
                                format!("web-canvas-group-{group_id}"),
                                "Create group",
                                None,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.group_canvas_selection(node, cx);
                                },
                            )),
                        )
                    })
                    .when(selected_canvas_edge, |toolbar| {
                        let edge_id = scene.selection.edges.first().cloned().unwrap_or_default();
                        let label = scene
                            .edge(&edge_id)
                            .and_then(|edge| edge.label.clone())
                            .unwrap_or_default();
                        let label_action = if label.is_empty() {
                            "Add label"
                        } else {
                            "Edit label"
                        };
                        toolbar.child(
                            tft_shared_ui::specific::workspace::workspace_empty_action(
                                format!("web-canvas-edge-label-{group_id}"),
                                label_action,
                                None,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    cx.emit(WebWorkspaceEvent::CanvasEdgeLabelRequested {
                                        file: node,
                                        edge_id: edge_id.clone(),
                                        label: label.clone(),
                                    });
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .when(selected_canvas_edge, |toolbar| {
                        toolbar.child(
                            tft_shared_ui::specific::workspace::workspace_empty_action(
                                format!("web-canvas-edge-direction-{group_id}"),
                                "Cycle line direction",
                                None,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.cycle_canvas_edge_direction(node, cx);
                                },
                            )),
                        )
                    })
                    .when(selected_canvas_edge_has_label, |toolbar| {
                        toolbar.child(
                            tft_shared_ui::specific::workspace::workspace_empty_action(
                                format!("web-canvas-edge-remove-label-{group_id}"),
                                "Remove label",
                                None,
                                theme,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.remove_canvas_edge_label(node, cx);
                                },
                            )),
                        )
                    })
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-undo-{group_id}"),
                            "Undo",
                            None,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.undo_canvas(node, cx);
                        })),
                    )
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-redo-{group_id}"),
                            "Redo",
                            None,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.redo_canvas(node, cx);
                        })),
                    )
                    .child(
                        tft_shared_ui::specific::workspace::workspace_empty_action(
                            format!("web-canvas-delete-{group_id}"),
                            "Delete selected",
                            None,
                            theme,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_canvas_selection(node, cx);
                        })),
                    );
                return div()
                    .id(format!("web-canvas-preview-{group_id}"))
                    .size_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .child(toolbar)
                    .child(
                        div()
                            .px_3()
                            .pb_2()
                            .text_size(px(theme.base_font_size * 0.85))
                            .text_color(if self.canvas_errors.contains_key(&node) {
                                theme.tokens.background_modifier_error
                            } else {
                                theme.tokens.text_muted
                            })
                            .child(canvas_status),
                    )
                    .child(canvas_layer)
                    .into_any_element();
            }
        }
        if kind == tft_formats::FileKind::Video {
            if let Some(url) = self.media_previews.get(&node) {
                let video_url = url.clone();
                let title = self
                    .vault
                    .path(node)
                    .and_then(|path| path.rsplit('/').next())
                    .unwrap_or("Video")
                    .to_owned();
                let player_title = title.clone();
                return div()
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(24.))
                    .child(
                        div()
                            .w(px(480.))
                            .max_w_full()
                            .p(px(20.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_secondary)
                            .child(tft_shared_ui::foundation::assets::icon(
                                "film",
                                32.,
                                theme.tokens.text_muted,
                            ))
                            .child(
                                div()
                                    .text_size(px(theme.base_font_size))
                                    .text_color(theme.tokens.text_normal)
                                    .child(title),
                            )
                            .child(
                                tft_shared_ui::specific::workspace::workspace_empty_action(
                                    format!("web-video-play-{group_id}"),
                                    "Play video",
                                    None,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, _| {
                                        tft_drive_web::open_video_player(&video_url, &player_title);
                                    },
                                )),
                            ),
                    )
                    .into_any_element();
            }
        }
        let label = match kind {
            tft_formats::FileKind::Canvas => "Canvas",
            tft_formats::FileKind::Pdf => "PDF",
            tft_formats::FileKind::Image => "Image",
            tft_formats::FileKind::Audio => "Audio",
            tft_formats::FileKind::Video => "Video",
            _ => "File",
        };
        tft_shared_ui::specific::workspace::workspace_notice(
            format!("{label} preview is available in Google Drive"),
            self.media_preview_errors
                .get(&node)
                .or_else(|| self.pdf_errors.get(&node))
                .or_else(|| self.canvas_errors.get(&node))
                .map(|error| format!("{label} preview could not load: {error}"))
                .unwrap_or_else(|| {
                    if matches!(
                        kind,
                        tft_formats::FileKind::Image
                            | tft_formats::FileKind::Audio
                            | tft_formats::FileKind::Video
                    ) && self.media_preview_loading.contains(&node)
                    {
                        format!("Loading {} preview…", label.to_lowercase())
                    } else if kind == tft_formats::FileKind::Pdf && self.pdf_loading.contains(&node)
                    {
                        "Loading PDF…".to_owned()
                    } else if kind == tft_formats::FileKind::Canvas
                        && self.canvas_loading.contains(&node)
                    {
                        "Loading canvas preview…".to_owned()
                    } else {
                        "This file stays in your workspace tab. Open its Drive preview to view it."
                            .to_owned()
                    }
                }),
            tft_shared_ui::specific::workspace::workspace_empty_action(
                format!("web-drive-preview-{group_id}"),
                "Open in Google Drive",
                None,
                theme,
            )
            .on_click(cx.listener(move |this, _, _, _| {
                if let Some(BackendObjectId::Drive(id)) = this.vault.backend(node) {
                    tft_drive_web::open_drive_file(id);
                }
            })),
            theme,
        )
        .into_any_element()
    }
}

/// `1:05` / `1:02:03`, for the Drive audio preview.
fn clock(seconds: f64) -> String {
    let s = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor() as u64
    } else {
        0
    };
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
