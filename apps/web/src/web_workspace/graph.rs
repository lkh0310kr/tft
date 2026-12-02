use super::*;

impl WebWorkspace {
    pub(super) fn graph_node_hover_preview(
        &mut self,
        path: String,
        over: bool,
        position: Point<Pixels>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let node = self.vault.lookup(&path).ok();
        let anchor = Bounds::new(
            point(position.x - px(8.), position.y - px(8.)),
            size(px(16.), px(16.)),
        );
        self.file_tree_row_hover(
            node,
            path,
            over,
            anchor,
            modifiers,
            tft_app::page_preview::Source::Graph,
            cx,
        );
    }

    pub(super) fn render_graph_view(
        &self,
        group_id: u64,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        if !self.graph_simulation_started.replace(true) {
            let layout = self.graph_layout.clone();
            cx.spawn(async move |this, cx| loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let layout_for_step = layout.clone();
                let settled = cx
                    .background_executor()
                    .spawn(async move {
                        let mut layout = layout_for_step
                            .lock()
                            .unwrap_or_else(|error| error.into_inner());
                        layout.step();
                        layout.is_settled()
                    })
                    .await;
                if this.update(cx, |_, cx| cx.notify()).is_err() || settled {
                    break;
                }
            })
            .detach();
        }
        let data = self.graph_data.clone();
        let layout = self.graph_layout.clone();
        let node_count = data.nodes.len();
        let edge_count = data.edges.len();
        let is_local_graph = self.graph_local_center.is_some();
        let hovered_label = self
            .graph_hovered
            .get()
            .and_then(|index| data.nodes.get(index))
            .map(|node| node.label.clone());
        let entity = cx.entity();
        let paint_entity = entity.clone();
        let canvas_theme = theme.clone();
        let show_arrows = self.graph_config.show_arrow.unwrap_or(false);
        let line_size = self.graph_config.line_size_multiplier.unwrap_or(1.0);
        let node_size = self.graph_config.node_size_multiplier.unwrap_or(1.0);
        let text_fade = self.graph_config.text_fade_multiplier.unwrap_or(0.0);
        let group_rows = self
            .graph_config
            .color_groups
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let mut color: gpui::Hsla = gpui::rgb(group.color.rgb).into();
                color.a = group.color.a.clamp(0.0, 1.0);
                let query = if self.graph_editing_group == Some(index) {
                    self.graph_group_input.clone().into_any_element()
                } else {
                    div()
                        .id(SharedString::from(format!("web-graph-group-query-{index}")))
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .cursor_pointer()
                        .text_color(if group.query.is_empty() {
                            theme.tokens.text_faint
                        } else {
                            theme.tokens.text_normal
                        })
                        .child(if group.query.is_empty() {
                            "Enter query…".to_string()
                        } else {
                            group.query.clone()
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.edit_graph_group(index, window, cx)
                        }))
                        .into_any_element()
                };
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_2()
                    .py(px(2.))
                    .child(
                        div()
                            .id(SharedString::from(format!("web-graph-group-color-{index}")))
                            .w(px(16.))
                            .h(px(16.))
                            .rounded(px(3.))
                            .bg(color)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.cycle_graph_group_color(index, cx)
                            })),
                    )
                    .child(query)
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "web-graph-group-remove-{index}"
                            )))
                            .px_1()
                            .cursor_pointer()
                            .text_color(theme.tokens.text_muted)
                            .child("×")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_graph_group(index, cx)
                            })),
                    )
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let scale = self.graph_scale.get();
        let offset = self.graph_offset.get();
        let hovered = self.graph_hovered.get();
        div()
            .relative()
            .size_full()
            .bg(theme.tokens.background_primary)
            .child(canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |bounds, hitbox, window, paint_cx| {
                    let layout_for_events = layout.clone();
                    let layout = layout.lock().unwrap_or_else(|error| error.into_inner());
                    let positions = graph_screen_positions(&layout.bodies, bounds, scale, offset);
                    let boundary = layout.boundary.and_then(|(x, y, r)| {
                        graph_boundary_on_screen(x, y, r, &layout.bodies, bounds, scale, offset)
                    });
                    // Each plain link fades from its source end to its
                    // target, so direction reads without arrowheads. A graph
                    // too large for one primitive per edge keeps the flat
                    // batch stroke.
                    let gradient_edges = data.edges.len() <= 4000;
                    let mut links = PathBuilder::stroke(px(line_size));
                    let mut highlighted_links = PathBuilder::stroke(px(line_size * 1.5));
                    let mut arrows = PathBuilder::fill();
                    for &(from, to) in &data.edges {
                        if let (Some(a), Some(b)) =
                            (positions.get(from as usize), positions.get(to as usize))
                        {
                            let on = hovered == Some(from as usize) || hovered == Some(to as usize);
                            if on && gradient_edges {
                                let mut line = PathBuilder::stroke(px(line_size * 1.5));
                                line.move_to(*a);
                                line.line_to(*b);
                                if let Ok(path) = line.build() {
                                    let mut from_color = canvas_theme.tokens.interactive_accent;
                                    from_color.a *= 0.25;
                                    let angle = edge_gradient_angle(*a, *b);
                                    window.paint_path(
                                        path,
                                        gpui::linear_gradient(
                                            angle,
                                            gpui::LinearColorStop {
                                                color: from_color,
                                                percentage: 0.0,
                                            },
                                            gpui::LinearColorStop {
                                                color: canvas_theme.tokens.interactive_accent,
                                                percentage: 1.0,
                                            },
                                        ),
                                    );
                                }
                            } else if on {
                                highlighted_links.move_to(*a);
                                highlighted_links.line_to(*b);
                            } else if gradient_edges {
                                let mut line = PathBuilder::stroke(px(line_size));
                                line.move_to(*a);
                                line.line_to(*b);
                                if let Ok(path) = line.build() {
                                    let mut from_color = canvas_theme.tokens.graph_line;
                                    from_color.a *= 0.22;
                                    let angle = edge_gradient_angle(*a, *b);
                                    window.paint_path(
                                        path,
                                        gpui::linear_gradient(
                                            angle,
                                            gpui::LinearColorStop {
                                                color: from_color,
                                                percentage: 0.0,
                                            },
                                            gpui::LinearColorStop {
                                                color: canvas_theme.tokens.graph_line,
                                                percentage: 1.0,
                                            },
                                        ),
                                    );
                                }
                            } else {
                                links.move_to(*a);
                                links.line_to(*b);
                            }
                            if show_arrows {
                                let dx = (b.x - a.x).as_f32();
                                let dy = (b.y - a.y).as_f32();
                                let length = (dx * dx + dy * dy).sqrt().max(1.0);
                                let ux = dx / length;
                                let uy = dy / length;
                                let tip = point(b.x - px(3.0 * ux), b.y - px(3.0 * uy));
                                let base = point(tip.x - px(7.0 * ux), tip.y - px(7.0 * uy));
                                arrows.move_to(tip);
                                arrows.line_to(point(base.x - px(3.0 * uy), base.y + px(3.0 * ux)));
                                arrows.line_to(point(base.x + px(3.0 * uy), base.y - px(3.0 * ux)));
                                arrows.close();
                            }
                        }
                    }
                    if let Ok(path) = links.build() {
                        window.paint_path(path, canvas_theme.tokens.graph_line);
                    }
                    if let Ok(path) = highlighted_links.build() {
                        window.paint_path(path, canvas_theme.tokens.interactive_accent);
                    }
                    if show_arrows {
                        if let Ok(path) = arrows.build() {
                            window.paint_path(path, canvas_theme.tokens.text_muted);
                        }
                    }
                    if let Some((center, radius)) = boundary {
                        let steps = 96;
                        let mut ring = PathBuilder::stroke(px(1.0));
                        for i in 0..=steps {
                            let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                            let p = point(
                                center.x + px(radius * t.cos()),
                                center.y + px(radius * t.sin()),
                            );
                            if i == 0 {
                                ring.move_to(p);
                            } else {
                                ring.line_to(p);
                            }
                        }
                        if let Ok(path) = ring.build() {
                            let mut color = canvas_theme.tokens.graph_line;
                            color.a *= 0.45;
                            window.paint_path(path, color);
                        }
                    }
                    let style = window.text_style();
                    let line_height = window.line_height();
                    // A positive Text fade threshold brings labels in sooner.
                    let label_threshold = (0.4
                        + (node_count.max(1) as f32 / 300.0).ln().max(0.0) * 0.5
                        - text_fade * 0.5)
                        .max(0.05);
                    for (index, position) in positions.iter().enumerate() {
                        let node = data.nodes.get(index);
                        let degree = node.map(|node| node.degree).unwrap_or(0);
                        let radius = px((2.5 + (degree as f32).sqrt() * 1.2) * node_size);
                        let color = if hovered == Some(index) {
                            canvas_theme.tokens.interactive_accent
                        } else {
                            node.and_then(|node| node.color.as_ref())
                                .map(|color| {
                                    let mut color_value: gpui::Hsla = gpui::rgb(color.rgb).into();
                                    color_value.a = color.a.clamp(0.0, 1.0);
                                    color_value
                                })
                                .unwrap_or(canvas_theme.tokens.graph_node)
                        };
                        let mut quad = fill(
                            Bounds::new(
                                point(position.x - radius, position.y - radius),
                                size(radius * 2.0, radius * 2.0),
                            ),
                            color,
                        );
                        quad.corner_radii = gpui::Corners::all(radius);
                        window.paint_quad(quad);
                    }
                    // Labels after every node, best-connected first. A label
                    // is only spent where there is room, so hubs name
                    // themselves before leaves and lone nodes join last.
                    let mut order: Vec<usize> = (0..data.nodes.len()).collect();
                    order.sort_by(|&a, &b| {
                        data.nodes[b]
                            .degree
                            .cmp(&data.nodes[a].degree)
                            .then(a.cmp(&b))
                    });
                    let zoom_ratio = scale / label_threshold.max(0.01);
                    let label_budget = ((8.0 * zoom_ratio * zoom_ratio) as usize).clamp(4, 400);
                    let mut spots: Vec<Point<Pixels>> = Vec::new();
                    let mut spent = 0usize;
                    for &index in &order {
                        let node = &data.nodes[index];
                        let position = positions[index];
                        let radius = px((2.5 + (node.degree as f32).sqrt() * 1.2) * node_size);
                        if position.x + radius < bounds.left()
                            || position.x - radius > bounds.right()
                            || position.y + radius < bounds.top()
                            || position.y - radius > bounds.bottom()
                        {
                            continue;
                        }
                        let pinned = hovered == Some(index);
                        if !pinned {
                            if spent >= label_budget {
                                continue;
                            }
                            let zoomed = scale >= label_threshold
                                && (node.degree > 0 || scale >= label_threshold * 1.35);
                            if !zoomed {
                                continue;
                            }
                            let crowded = spots.iter().any(|q| {
                                let dx = (q.x - position.x).as_f32().abs();
                                let dy = (q.y - position.y).as_f32().abs();
                                dx < 60.0 && dy < 18.0
                            });
                            if crowded {
                                continue;
                            }
                        }
                        spent += 1;
                        spots.push(position);
                        let mut run = style.to_run(node.label.len());
                        run.color = if pinned {
                            canvas_theme.tokens.text_normal
                        } else {
                            canvas_theme.tokens.graph_text
                        };
                        let line = window.text_system().shape_line(
                            SharedString::from(node.label.clone()),
                            px(11.0),
                            &[run],
                            None,
                        );
                        let _ = line.paint(
                            point(position.x - line.width / 2.0, position.y + radius + px(3.0)),
                            line_height,
                            gpui::TextAlign::Left,
                            None,
                            window,
                            paint_cx,
                        );
                    }
                    drop(layout);
                    let hover_positions = positions.clone();
                    let hover_nodes = data.nodes.clone();
                    let e = paint_entity.clone();
                    let hb = hitbox.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble
                            && event.button == MouseButton::Left
                            && hb.is_hovered(window)
                        {
                            e.update(cx, |this, _| {
                                this.graph_drag_start.set(Some(event.position));
                                this.graph_drag_moved.set(false);
                            });
                        }
                    });
                    let e = paint_entity.clone();
                    let hb = hitbox.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        if hb.is_hovered(window) {
                            e.update(cx, |this, cx| {
                                if let Some(start) = this.graph_drag_start.get() {
                                    if (event.position.x - start.x).abs() > px(3.)
                                        || (event.position.y - start.y).abs() > px(3.)
                                    {
                                        this.graph_drag_moved.set(true);
                                    }
                                    let origin = this.graph_offset.get();
                                    this.graph_offset.set((
                                        origin.0 + (event.position.x - start.x).as_f32(),
                                        origin.1 + (event.position.y - start.y).as_f32(),
                                    ));
                                    this.graph_drag_start.set(Some(event.position));
                                    cx.notify();
                                } else {
                                    let nearest = hover_positions
                                        .iter()
                                        .enumerate()
                                        .filter_map(|(index, position)| {
                                            let dx = (event.position.x - position.x).as_f32();
                                            let dy = (event.position.y - position.y).as_f32();
                                            let distance = dx * dx + dy * dy;
                                            (distance <= 144.0).then_some((index, distance))
                                        })
                                        .min_by(|left, right| left.1.total_cmp(&right.1))
                                        .map(|(index, _)| index);
                                    let previous = this.graph_hovered.get();
                                    if previous != nearest {
                                        if let Some(index) = previous {
                                            if let (Some(position), Some(node)) =
                                                (hover_positions.get(index), hover_nodes.get(index))
                                            {
                                                this.graph_node_hover_preview(
                                                    node.id.clone(),
                                                    false,
                                                    *position,
                                                    event.modifiers,
                                                    cx,
                                                );
                                            }
                                        }
                                        this.graph_hovered.set(nearest);
                                        if let Some(index) = nearest {
                                            if let (Some(position), Some(node)) =
                                                (hover_positions.get(index), hover_nodes.get(index))
                                            {
                                                this.graph_node_hover_preview(
                                                    node.id.clone(),
                                                    true,
                                                    *position,
                                                    event.modifiers,
                                                    cx,
                                                );
                                            }
                                        }
                                        cx.notify();
                                    }
                                }
                            });
                        } else {
                            e.update(cx, |this, cx| {
                                if this.graph_drag_start.get().is_none() {
                                    let previous = this.graph_hovered.replace(None);
                                    if let Some(index) = previous {
                                        if let (Some(position), Some(node)) =
                                            (hover_positions.get(index), hover_nodes.get(index))
                                        {
                                            this.graph_node_hover_preview(
                                                node.id.clone(),
                                                false,
                                                *position,
                                                event.modifiers,
                                                cx,
                                            );
                                        }
                                        cx.notify();
                                    }
                                }
                            });
                        }
                    });
                    let e = paint_entity.clone();
                    let data = data.clone();
                    let layout = layout_for_events.clone();
                    let hb = hitbox.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let was_click = e.update(cx, |this, _| {
                            this.graph_drag_start.take().is_some()
                                && !this.graph_drag_moved.replace(false)
                        });
                        if was_click && event.button == MouseButton::Left && hb.is_hovered(window) {
                            let layout = layout.lock().unwrap_or_else(|error| error.into_inner());
                            let current_scale = e.update(cx, |this, _| this.graph_scale.get());
                            let current_offset = e.update(cx, |this, _| this.graph_offset.get());
                            let positions = graph_screen_positions(
                                &layout.bodies,
                                bounds,
                                current_scale,
                                current_offset,
                            );
                            let nearest = positions
                                .iter()
                                .enumerate()
                                .filter_map(|(index, position)| {
                                    let dx = (event.position.x - position.x).as_f32();
                                    let dy = (event.position.y - position.y).as_f32();
                                    let distance = dx * dx + dy * dy;
                                    (distance <= 100.0).then_some((index, distance))
                                })
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                                .map(|(index, _)| index);
                            if let Some(path) = nearest
                                .and_then(|index| data.nodes.get(index))
                                .map(|node| node.id.clone())
                            {
                                e.update(cx, |this, cx| {
                                    this.activate_group(group_id, cx);
                                    if let Ok(node) = this.vault.lookup(&path) {
                                        this.open(node, path, false, window, cx);
                                    }
                                });
                            }
                        }
                    });
                    let e = paint_entity.clone();
                    let hb = hitbox.clone();
                    window.on_mouse_event(move |event: &ScrollWheelEvent, phase, window, cx| {
                        if phase == DispatchPhase::Bubble && hb.should_handle_scroll(window) {
                            let delta = event.delta.pixel_delta(window.line_height()).y.as_f32();
                            e.update(cx, |this, cx| {
                                this.graph_scale.set(
                                    (this.graph_scale.get() * (delta * 0.002).exp())
                                        .clamp(0.1, 8.0),
                                );
                                cx.notify();
                            });
                        }
                    });
                },
            ))
            .child(
                div()
                    .absolute()
                    .top_2()
                    .right_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when_some(hovered_label, |element, label| {
                        element.child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.tokens.text_normal)
                                .child(label),
                        )
                    })
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme.tokens.text_muted)
                            .child(format!("{node_count} nodes, {edge_count} links")),
                    )
                    .child(
                        div()
                            .id("web-graph-toggle-local")
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(if is_local_graph {
                                theme.tokens.interactive_accent
                            } else {
                                theme.tokens.background_secondary
                            })
                            .text_color(theme.tokens.text_normal)
                            .cursor_pointer()
                            .child(if is_local_graph {
                                "Local"
                            } else {
                                "Local graph"
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_graph_local(group_id, cx)
                            })),
                    )
                    .child(
                        div()
                            .id("web-graph-zoom-out")
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(theme.tokens.background_secondary)
                            .text_color(theme.tokens.text_normal)
                            .cursor_pointer()
                            .child("−")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.graph_scale
                                    .set((this.graph_scale.get() / 1.25).max(0.1));
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("web-graph-zoom-in")
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(theme.tokens.background_secondary)
                            .text_color(theme.tokens.text_normal)
                            .cursor_pointer()
                            .child("+")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.graph_scale
                                    .set((this.graph_scale.get() * 1.25).min(8.0));
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("web-graph-fit")
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .bg(theme.tokens.background_secondary)
                            .text_color(theme.tokens.text_normal)
                            .cursor_pointer()
                            .child("Fit")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.graph_scale.set(1.0);
                                this.graph_offset.set((0.0, 0.0));
                                cx.notify();
                            })),
                    ),
            )
            .child(if self.graph_panel_open {
                div()
                    .id("web-graph-controls")
                    .absolute()
                    .top_2()
                    .left_2()
                    .w(px(240.))
                    .max_h_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.tokens.menu_border_color)
                    .bg(theme.tokens.menu_background)
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .px_2()
                            .py_2()
                            .border_b_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .text_color(theme.tokens.text_normal)
                            .child("Graph settings")
                            .child(
                                div()
                                    .id("web-graph-controls-close")
                                    .cursor_pointer()
                                    .child("×")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.graph_panel_open = false;
                                        this.emit_workspace_state(cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(div().px_2().py_2().child(self.graph_search_input.clone()))
                    .when(self.graph_local_center.is_some(), |panel| {
                        panel
                            .child(
                                div()
                                    .px_2()
                                    .pt_1()
                                    .pb_1()
                                    .text_color(theme.tokens.text_muted)
                                    .child("Local graph"),
                            )
                            .child(self.graph_slider_row(WebGraphSlider::Depth, &theme, cx))
                            .child(self.graph_local_option_row(
                                "Incoming links",
                                "localBacklinks",
                                self.graph_local_options.backlinks,
                                &theme,
                                cx,
                            ))
                            .child(self.graph_local_option_row(
                                "Outgoing links",
                                "localForelinks",
                                self.graph_local_options.forelinks,
                                &theme,
                                cx,
                            ))
                            .child(self.graph_local_option_row(
                                "Neighbor links",
                                "localInterlinks",
                                self.graph_local_options.interlinks,
                                &theme,
                                cx,
                            ))
                    })
                    .child(
                        div()
                            .px_2()
                            .pt_2()
                            .pb_1()
                            .text_color(theme.tokens.text_muted)
                            .child("Filters"),
                    )
                    .child(self.graph_setting_row(
                        "Tags",
                        "showTags",
                        self.graph_config.show_tags.unwrap_or(false),
                        &theme,
                        cx,
                    ))
                    .child(self.graph_setting_row(
                        "Attachments",
                        "showAttachments",
                        self.graph_config.show_attachments.unwrap_or(false),
                        &theme,
                        cx,
                    ))
                    .when(self.graph_local_center.is_none(), |panel| {
                        panel.child(self.graph_setting_row(
                            "Orphans",
                            "showOrphans",
                            self.graph_config.show_orphans.unwrap_or(true),
                            &theme,
                            cx,
                        ))
                    })
                    .child(
                        div()
                            .px_2()
                            .pt_2()
                            .pb_1()
                            .text_color(theme.tokens.text_muted)
                            .child("Groups"),
                    )
                    .children(group_rows)
                    .child(
                        div().px_2().py_1().child(
                            div()
                                .id("web-graph-group-add")
                                .px_2()
                                .py_1()
                                .rounded(px(4.))
                                .bg(theme.tokens.interactive_normal)
                                .text_color(theme.tokens.text_normal)
                                .cursor_pointer()
                                .child("New group")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.add_graph_group(window, cx)
                                })),
                        ),
                    )
                    .child(
                        div()
                            .px_2()
                            .pt_2()
                            .pb_1()
                            .text_color(theme.tokens.text_muted)
                            .child("Display"),
                    )
                    .when(self.graph_local_center.is_none(), |panel| {
                        panel.child(self.graph_scope_row(&theme, cx))
                    })
                    .child(self.graph_setting_row(
                        "Arrows",
                        "showArrow",
                        self.graph_config.show_arrow.unwrap_or(false),
                        &theme,
                        cx,
                    ))
                    .child(self.graph_slider_row(WebGraphSlider::TextFade, &theme, cx))
                    .child(self.graph_slider_row(WebGraphSlider::NodeSize, &theme, cx))
                    .child(self.graph_slider_row(WebGraphSlider::LinkSize, &theme, cx))
                    .child(
                        div()
                            .px_2()
                            .pt_2()
                            .pb_1()
                            .text_color(theme.tokens.text_muted)
                            .child("Forces"),
                    )
                    .child(self.graph_slider_row(WebGraphSlider::Center, &theme, cx))
                    .child(self.graph_slider_row(WebGraphSlider::Repel, &theme, cx))
                    .child(self.graph_slider_row(WebGraphSlider::Link, &theme, cx))
                    .child(self.graph_slider_row(WebGraphSlider::LinkDistance, &theme, cx))
                    .into_any_element()
            } else {
                div()
                    .absolute()
                    .top_2()
                    .left_2()
                    .id("web-graph-controls-open")
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .bg(theme.tokens.background_secondary)
                    .text_color(theme.tokens.text_normal)
                    .cursor_pointer()
                    .child("⚙")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.graph_panel_open = true;
                        this.emit_workspace_state(cx);
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .into_any_element()
    }

    pub(super) fn schedule_graph_rebuild(&mut self, cx: &mut Context<Self>, persist: bool) {
        self.graph_refresh_generation = self.graph_refresh_generation.wrapping_add(1);
        let generation = self.graph_refresh_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            this.update(cx, |this, cx| {
                if this.graph_refresh_generation != generation {
                    return;
                }
                let (data, layout) = build_web_graph(
                    &this.vault,
                    &this.search_documents,
                    &this.excluded,
                    &this.graph_config,
                    this.graph_scope.as_deref(),
                    this.graph_local_center.as_deref(),
                    this.graph_local_options,
                );
                this.graph_data = Arc::new(data);
                this.graph_layout = Arc::new(Mutex::new(layout));
                this.graph_simulation_started.set(false);
                this.graph_hovered.set(None);
                this.graph_scale.set(1.0);
                this.graph_offset.set((0.0, 0.0));
                if persist {
                    this.emit_workspace_state(cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn toggle_graph_flag(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let (slot, default) = match key {
            "showTags" => (&mut self.graph_config.show_tags, false),
            "showAttachments" => (&mut self.graph_config.show_attachments, false),
            "showOrphans" => (&mut self.graph_config.show_orphans, true),
            "showArrow" => (&mut self.graph_config.show_arrow, false),
            _ => return,
        };
        *slot = Some(!slot.unwrap_or(default));
        if key != "showArrow" {
            self.rebuild_graph_data();
        }
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn rebuild_graph_data(&mut self) {
        let (data, layout) = build_web_graph(
            &self.vault,
            &self.search_documents,
            &self.excluded,
            &self.graph_config,
            self.graph_scope.as_deref(),
            self.graph_local_center.as_deref(),
            self.graph_local_options,
        );
        self.graph_data = Arc::new(data);
        self.graph_layout = Arc::new(Mutex::new(layout));
        self.graph_simulation_started.set(false);
        self.graph_hovered.set(None);
    }

    pub(super) fn open_local_graph(
        &mut self,
        group_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .and_then(|tab| tab.path.clone())
            .filter(|path| self.vault.lookup(path).is_ok())
        else {
            return;
        };
        let graph_is_open = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .is_some_and(|tab| tab.mode == ViewMode::Graph);
        self.graph_local_center = Some(path);
        self.rebuild_graph_data();
        if !graph_is_open {
            self.toggle_graph_view(group_id, window, cx);
        } else {
            self.radial_tree_active.remove(&group_id);
            self.activate_group(group_id, cx);
            self.publish_test_state();
            self.emit_workspace_state(cx);
            cx.notify();
        }
    }

    pub(super) fn toggle_graph_local(&mut self, group_id: u64, cx: &mut Context<Self>) {
        if self.graph_local_center.is_some() {
            self.graph_local_center = None;
        } else {
            let Some(center) = self
                .model
                .group(group_id)
                .and_then(|group| group.active())
                .and_then(|tab| tab.path.clone())
                .filter(|path| self.vault.lookup(path).is_ok())
            else {
                return;
            };
            self.graph_local_center = Some(center);
        }
        self.rebuild_graph_data();
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn follow_local_graph_center(&mut self, path: &str) {
        if self.graph_local_center.is_some() && self.graph_local_center.as_deref() != Some(path) {
            self.graph_local_center = Some(path.to_owned());
            self.rebuild_graph_data();
        }
    }

    pub(super) fn toggle_local_graph_option(&mut self, key: &'static str, cx: &mut Context<Self>) {
        match key {
            "localBacklinks" => {
                self.graph_local_options.backlinks = !self.graph_local_options.backlinks
            }
            "localForelinks" => {
                self.graph_local_options.forelinks = !self.graph_local_options.forelinks
            }
            "localInterlinks" => {
                self.graph_local_options.interlinks = !self.graph_local_options.interlinks
            }
            _ => return,
        }
        if self.graph_local_center.is_some() {
            self.rebuild_graph_data();
        }
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn add_graph_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.graph_config.color_groups.len();
        let rgb = WEB_GRAPH_GROUP_COLORS[index % WEB_GRAPH_GROUP_COLORS.len()];
        self.graph_config
            .color_groups
            .push(tft_formats::config::GraphColorGroup {
                query: String::new(),
                color: tft_formats::config::GraphColor { a: 1.0, rgb },
                extra: Default::default(),
            });
        self.edit_graph_group(index, window, cx);
        self.emit_workspace_state(cx);
    }

    pub(super) fn edit_graph_group(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(query) = self
            .graph_config
            .color_groups
            .get(index)
            .map(|group| group.query.clone())
        else {
            return;
        };
        self.graph_editing_group = Some(index);
        self.graph_group_input.update(cx, |input, cx| {
            input.set_text(query, cx);
            input.select_all(cx);
        });
        window.focus(&self.graph_group_input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn commit_graph_group(&mut self, cx: &mut Context<Self>) {
        let Some(index) = self.graph_editing_group.take() else {
            return;
        };
        let query = self.graph_group_input.read(cx).text().to_string();
        let Some(group) = self.graph_config.color_groups.get_mut(index) else {
            return;
        };
        if group.query == query {
            self.emit_workspace_state(cx);
            cx.notify();
            return;
        }
        group.query = query;
        self.rebuild_graph_data();
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn cycle_graph_group_color(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(group) = self.graph_config.color_groups.get_mut(index) else {
            return;
        };
        let next = WEB_GRAPH_GROUP_COLORS
            .iter()
            .position(|color| *color == group.color.rgb)
            .map(|position| (position + 1) % WEB_GRAPH_GROUP_COLORS.len())
            .unwrap_or(0);
        group.color.rgb = WEB_GRAPH_GROUP_COLORS[next];
        self.rebuild_graph_data();
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn remove_graph_group(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.graph_config.color_groups.len() {
            return;
        }
        self.graph_config.color_groups.remove(index);
        self.graph_editing_group = None;
        self.rebuild_graph_data();
        self.emit_workspace_state(cx);
        cx.notify();
    }

    /// The folders the graph can be limited to: the whole vault or one of
    /// its top-level folders. Folders filter the graph; they do not shape
    /// the layout.
    pub(super) fn graph_scope_row(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let current = self.graph_scope.as_deref().unwrap_or("");
        let mut folders: Vec<String> = self
            .vault
            .folders()
            .into_iter()
            .filter(|folder| !folder.contains('/'))
            .collect();
        folders.sort();
        let mut chips = div().flex().flex_row().flex_wrap().gap_1();
        for scope in std::iter::once(String::new()).chain(folders) {
            let label = if scope.is_empty() {
                "Vault".to_string()
            } else {
                scope.clone()
            };
            let active = scope == current;
            let value = (!scope.is_empty()).then_some(scope.clone());
            chips = chips.child(
                div()
                    .id(SharedString::from(format!(
                        "web-graph-scope-{}",
                        if scope.is_empty() {
                            "vault"
                        } else {
                            scope.as_str()
                        }
                    )))
                    .px_1()
                    .py(px(1.))
                    .rounded(px(3.))
                    .cursor_pointer()
                    .when(active, |cell| cell.bg(theme.tokens.interactive_normal))
                    .text_color(if active {
                        theme.tokens.text_normal
                    } else {
                        theme.tokens.text_muted
                    })
                    .hover(|cell| cell.bg(theme.tokens.background_modifier_hover))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.set_graph_scope(value.clone(), cx)),
                    )
                    .child(label),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_1()
            .child(div().text_color(theme.tokens.text_muted).child("Folder"))
            .child(chips)
    }

    pub(super) fn set_graph_scope(&mut self, scope: Option<String>, cx: &mut Context<Self>) {
        if self.graph_scope == scope {
            return;
        }
        self.graph_scope = scope;
        self.rebuild_graph_data();
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn graph_setting_row(
        &self,
        label: &'static str,
        key: &'static str,
        enabled: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("web-graph-setting-{key}")))
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .cursor_pointer()
            .hover(|style| style.bg(theme.tokens.background_modifier_hover))
            .text_color(theme.tokens.text_normal)
            .child(label)
            .child(if enabled { "On" } else { "Off" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_graph_flag(key, cx)))
    }

    pub(super) fn graph_local_option_row(
        &self,
        label: &'static str,
        key: &'static str,
        enabled: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(SharedString::from(format!("web-graph-setting-{key}")))
            .flex()
            .items_center()
            .justify_between()
            .px_2()
            .py_1()
            .cursor_pointer()
            .hover(|style| style.bg(theme.tokens.background_modifier_hover))
            .text_color(theme.tokens.text_normal)
            .child(label)
            .child(if enabled { "On" } else { "Off" })
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_local_graph_option(key, cx)))
    }

    pub(super) fn graph_slider_to(
        &mut self,
        slider: WebGraphSlider,
        bounds: Bounds<Pixels>,
        x: Pixels,
        cx: &mut Context<Self>,
    ) {
        let width = bounds.size.width.as_f32().max(1.0);
        let fraction = (x.as_f32() - bounds.left().as_f32()) / width;
        let value = slider.value_at(fraction);
        slider.set(&mut self.graph_config, &mut self.graph_local_options, value);
        if slider == WebGraphSlider::Depth {
            self.rebuild_graph_data();
        }
        if matches!(
            slider,
            WebGraphSlider::Center
                | WebGraphSlider::Repel
                | WebGraphSlider::Link
                | WebGraphSlider::LinkDistance
        ) {
            let mut layout = self
                .graph_layout
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let restart_simulation = layout.is_settled();
            let defaults = tft_graph::Forces::default();
            layout.forces = tft_graph::Forces {
                center: self.graph_config.center_strength.unwrap_or(defaults.center),
                repel: self.graph_config.repel_strength.unwrap_or(defaults.repel),
                link: self.graph_config.link_strength.unwrap_or(defaults.link),
                link_distance: self
                    .graph_config
                    .link_distance
                    .unwrap_or(defaults.link_distance),
            };
            layout.reheat();
            if restart_simulation {
                self.graph_simulation_started.set(false);
            }
        }
        cx.notify();
    }

    pub(super) fn graph_slider_row(
        &self,
        slider: WebGraphSlider,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let value = slider.value(&self.graph_config, self.graph_local_options);
        let (min, max, _) = slider.range();
        let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let entity = cx.entity();
        let track_color = theme.tokens.slider_track_background;
        let fill_color = theme.tokens.slider_fill_background;
        let knob_color = theme.tokens.slider_thumb_background;
        let track = canvas(
            move |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |bounds, hitbox, window, _cx| {
                let y = bounds.center().y;
                let line = Bounds::new(
                    point(bounds.left(), y - px(2.0)),
                    size(bounds.size.width, px(4.0)),
                );
                let filled = bounds.size.width * fraction;
                let mut background = fill(line, track_color);
                background.corner_radii = gpui::Corners::all(px(2.0));
                window.paint_quad(background);
                let mut progress =
                    fill(Bounds::new(line.origin, size(filled, px(4.0))), fill_color);
                progress.corner_radii = gpui::Corners::all(px(2.0));
                window.paint_quad(progress);
                let mut knob = fill(
                    Bounds::new(
                        point(bounds.left() + filled - px(6.0), y - px(6.0)),
                        size(px(12.0), px(12.0)),
                    ),
                    knob_color,
                );
                knob.corner_radii = gpui::Corners::all(px(6.0));
                window.paint_quad(knob);

                let down_entity = entity.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        cx.stop_propagation();
                        down_entity.update(cx, |this, cx| {
                            this.graph_slider_drag.set(Some(slider));
                            this.graph_slider_to(slider, bounds, event.position.x, cx);
                        });
                    }
                });
                let move_entity = entity.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && move_entity.read(cx).graph_slider_drag.get() == Some(slider)
                    {
                        move_entity.update(cx, |this, cx| {
                            this.graph_slider_to(slider, bounds, event.position.x, cx)
                        });
                    }
                });
                let up_entity = entity.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble
                        && up_entity.read(cx).graph_slider_drag.get() == Some(slider)
                    {
                        up_entity.update(cx, |this, cx| {
                            this.graph_slider_drag.set(None);
                            this.emit_workspace_state(cx);
                        });
                    }
                });
            },
        )
        .w(px(96.))
        .h(px(18.));
        let shown = if slider.range().2 >= 1.0 {
            format!("{value:.0}")
        } else {
            format!("{value:.2}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .py(px(3.))
            .child(
                div()
                    .text_color(theme.tokens.text_normal)
                    .child(slider.label()),
            )
            .child(
                div().flex().items_center().gap_1().child(track).child(
                    div()
                        .w(px(30.))
                        .text_right()
                        .text_color(theme.tokens.text_muted)
                        .child(shown),
                ),
            )
    }

    pub(super) fn toggle_graph_view(
        &mut self,
        group_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.model.group(group_id).is_none() {
            return;
        }
        self.activate_group(group_id, cx);
        let Some((node, path, mode)) = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .map(|tab| (tab.node, tab.path.clone(), tab.mode))
        else {
            return;
        };
        if mode == ViewMode::Terminal {
            return;
        }
        if mode.is_editing() {
            self.store_editor_text(node, cx);
        }
        if mode == ViewMode::Graph && self.radial_tree_active.remove(&group_id) {
            cx.notify();
            return;
        }
        let offset = self.document_view_offset(group_id, mode, cx);
        let next = if mode == ViewMode::Graph {
            self.graph_previous_modes
                .remove(&group_id)
                .filter(|(previous_node, previous_path, _)| {
                    *previous_node == node && previous_path == &path
                })
                .map(|(_, _, previous_mode)| previous_mode)
                .unwrap_or(ViewMode::Reading)
        } else {
            self.radial_tree_active.remove(&group_id);
            self.graph_previous_modes
                .insert(group_id, (node, path.clone(), mode));
            ViewMode::Graph
        };
        if let Some(tab) = self
            .model
            .group_mut(group_id)
            .and_then(|group| group.active_mut())
        {
            if let (Some(node), Some(path)) = (node, path) {
                tab.open_node(node, path, next, offset);
            } else {
                tab.mode = next;
            }
        }
        if next == ViewMode::Reading {
            self.refresh_reading(cx);
        } else if next.is_editing() {
            self.focus_editor(window, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }
}

/// The CSS-style angle for a gradient that runs from `from` to `to`: 0°
/// points up and the angle grows clockwise.
fn edge_gradient_angle(from: Point<Pixels>, to: Point<Pixels>) -> f32 {
    let dx = (to.x - from.x).as_f32();
    let dy = (to.y - from.y).as_f32();
    let angle = dx.atan2(-dy).to_degrees();
    if angle < 0.0 {
        angle + 360.0
    } else {
        angle
    }
}
