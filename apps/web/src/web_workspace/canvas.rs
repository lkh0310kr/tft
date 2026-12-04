use super::*;

impl WebWorkspace {
    pub(super) fn load_canvas(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if self.canvas_scenes.contains_key(&node) || !self.canvas_loading.insert(node) {
            return;
        }
        let Some(BackendObjectId::Drive(id)) = self.vault.backend(node) else {
            self.canvas_loading.remove(&node);
            self.canvas_errors
                .insert(node, "The file is not stored in Google Drive.".into());
            return;
        };
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = async {
                let text = tft_drive_web::read_file(&id).await?;
                let canvas = tft_formats::canvas::Canvas::from_json(&text)
                    .map_err(|error| error.to_string())?;
                Ok::<_, String>(tft_app::canvas_core::Scene::new(canvas))
            }
            .await;
            this.update(cx, |this, cx| {
                this.canvas_loading.remove(&node);
                match result {
                    Ok(scene) => {
                        this.canvas_scenes.insert(node, scene);
                        this.canvas_errors.remove(&node);
                    }
                    Err(error) => {
                        this.canvas_errors.insert(node, error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the call carries the view's state at this boundary"
    )]
    pub(super) fn begin_canvas_drag(
        &mut self,
        file: NodeId,
        node_id: String,
        position: Point<Pixels>,
        scale: f64,
        additive: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if !additive
            && self
                .canvas_card_editor
                .as_ref()
                .is_some_and(|editor| editor.file == file && editor.id == node_id)
        {
            return;
        }
        if self
            .canvas_card_editor
            .as_ref()
            .is_some_and(|editor| additive || editor.file != file || editor.id != node_id)
        {
            self.close_canvas_card_editor(window, cx);
            if self.canvas_saving.contains(&file) {
                return;
            }
        }
        let Some(scene) = self.canvas_scenes.get_mut(&file) else {
            return;
        };
        if additive {
            scene.selection.toggle_node(&node_id);
            cx.notify();
            return;
        }
        if !scene.selection.has_node(&node_id) {
            scene.selection = tft_app::canvas_core::Selection::only_node(&node_id);
        }
        scene.begin();
        self.canvas_drag = Some(WebCanvasDrag {
            file,
            node_id,
            last: position,
            scale,
            resize_handle: None,
        });
        cx.notify();
    }

    pub(super) fn zoom_canvas(&mut self, file: NodeId, zoom_in: bool, cx: &mut Context<Self>) {
        let viewport = self.canvas_viewports.entry(file).or_default();
        let next = if zoom_in {
            viewport.zoom * 1.2
        } else {
            viewport.zoom / 1.2
        };
        viewport.zoom = next.clamp(0.25, 4.0);
        self.emit_workspace_state(cx);
        cx.notify();
    }

    pub(super) fn reset_canvas_zoom(&mut self, file: NodeId, cx: &mut Context<Self>) {
        self.canvas_viewports
            .insert(file, WebCanvasViewport::default());
        self.emit_workspace_state(cx);
        cx.notify();
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the call carries the view's state at this boundary"
    )]
    pub(super) fn begin_canvas_resize(
        &mut self,
        file: NodeId,
        node_id: String,
        handle: tft_app::canvas_core::Handle,
        position: Point<Pixels>,
        scale: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if self
            .canvas_card_editor
            .as_ref()
            .is_some_and(|editor| editor.file != file || editor.id != node_id)
        {
            self.close_canvas_card_editor(window, cx);
            if self.canvas_saving.contains(&file) {
                return;
            }
        }
        let Some(scene) = self.canvas_scenes.get_mut(&file) else {
            return;
        };
        scene.begin();
        scene.selection = tft_app::canvas_core::Selection::only_node(&node_id);
        self.canvas_drag = Some(WebCanvasDrag {
            file,
            node_id,
            last: position,
            scale,
            resize_handle: Some(handle),
        });
        cx.notify();
    }

    pub(super) fn add_canvas_text(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            let center = tft_app::canvas_core::bounds(&scene.canvas.nodes)
                .map(|bounds| bounds.center())
                .unwrap_or_else(|| tft_app::canvas_core::Point::new(125.0, 30.0));
            scene.begin();
            scene.add_text_card(
                tft_app::canvas_core::Point::new(center.x - 125.0, center.y - 30.0),
                "New card",
            );
            scene.commit();
        }
        self.save_canvas(file, cx);
        cx.notify();
    }

    pub(super) fn group_canvas_selection(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        let dirty = if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if scene.selection.nodes.len() < 2 {
                return;
            }
            scene.begin();
            let _ = scene.group_selection(40.0);
            scene.commit();
            scene.is_dirty()
        } else {
            false
        };
        if dirty {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn cycle_canvas_edge_direction(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        let dirty = if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if !scene.selection.nodes.is_empty() || scene.selection.edges.len() != 1 {
                return;
            }
            scene.begin();
            for id in scene.selection.edges.clone() {
                let Some(edge) = scene.edge(&id) else {
                    continue;
                };
                let ends = tft_app::canvas_core::edge_ends(edge);
                let (from_arrow, to_arrow) = match ends {
                    (false, true) => (true, true),
                    (true, true) => (false, false),
                    _ => (false, true),
                };
                scene.set_edge_ends(&id, from_arrow, to_arrow);
            }
            scene.commit();
            scene.is_dirty()
        } else {
            false
        };
        if dirty {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn remove_canvas_edge_label(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        let dirty = if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if !scene.selection.nodes.is_empty() || scene.selection.edges.is_empty() {
                return;
            }
            scene.begin();
            for id in scene.selection.edges.clone() {
                scene.set_edge_label(&id, "");
            }
            scene.commit();
            scene.is_dirty()
        } else {
            false
        };
        if dirty {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub fn set_canvas_edge_label(
        &mut self,
        file: NodeId,
        edge_id: String,
        label: String,
        cx: &mut Context<Self>,
    ) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        let dirty = if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if scene.edge(&edge_id).is_none() {
                return;
            }
            scene.begin();
            scene.set_edge_label(&edge_id, label.trim());
            scene.commit();
            scene.is_dirty()
        } else {
            false
        };
        if dirty {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn set_canvas_selection_color(
        &mut self,
        file: NodeId,
        color: tft_app::canvas_core::Color,
        cx: &mut Context<Self>,
    ) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        let editing = self
            .canvas_card_editor
            .as_ref()
            .is_some_and(|editor| editor.file == file);
        let dirty = if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if !editing {
                scene.begin();
            }
            scene.set_selection_color(color);
            if !editing {
                scene.commit();
            }
            scene.is_dirty()
        } else {
            false
        };
        if dirty && !editing {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn edit_canvas_text(
        &mut self,
        file: NodeId,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if self
            .canvas_card_editor
            .as_ref()
            .is_some_and(|editor| editor.file == file && editor.id == id)
        {
            if let Some(editor) = &self.canvas_card_editor {
                let focus = editor.editor.read(cx).focus_handle_ref().clone();
                window.focus(&focus, cx);
            }
            return;
        }
        if self.canvas_card_editor.is_some() {
            self.close_canvas_card_editor(window, cx);
            if self.canvas_saving.contains(&file) {
                return;
            }
        }
        let Some(scene) = self.canvas_scenes.get(&file) else {
            return;
        };
        let Some(node) = scene
            .node(&id)
            .filter(|node| node.kind == tft_formats::canvas::NodeType::Text)
        else {
            return;
        };
        let text = node.text.clone().unwrap_or_default();
        if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            scene.selection = tft_app::canvas_core::Selection::only_node(&id);
            scene.begin();
        }
        let path: SharedString = self.vault.path(file).unwrap_or_default().into();
        let editor = cx.new(|cx| Editor::new(window, cx));
        self.install_embed_source(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.set_readable_line_length(false);
            editor.set_live_preview(true, cx);
            editor.set_text(path, text, cx);
        });
        let card_id = id.clone();
        let subscription = cx.subscribe(
            &editor,
            move |this, editor, event: &tft_app::editor::EditorEvent, cx| match event {
                tft_app::editor::EditorEvent::Edited => {
                    if let Some(scene) = this.canvas_scenes.get_mut(&file) {
                        scene.set_text(&card_id, editor.read(cx).text());
                    }
                    cx.notify();
                }
                tft_app::editor::EditorEvent::OpenLink(target)
                | tft_app::editor::EditorEvent::OpenLinkInNewTab(target) => match target {
                    reading::LinkTarget::External(url) => cx.open_url(url),
                    _ => {
                        let new_tab =
                            matches!(event, tft_app::editor::EditorEvent::OpenLinkInNewTab(_));
                        this.pending_link_source = None;
                        this.pending_link = Some((target.clone(), new_tab));
                        cx.notify();
                    }
                },
                _ => {}
            },
        );
        self.canvas_card_editor = Some(WebCanvasCardEditor {
            file,
            id,
            editor,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub(super) fn close_canvas_card_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self.canvas_card_editor.take() else {
            return;
        };
        if let Some(scene) = self.canvas_scenes.get_mut(&card.file) {
            let text = card.editor.read(cx).text().to_string();
            if text.trim().is_empty() {
                let selection = std::mem::take(&mut scene.selection);
                scene.selection = tft_app::canvas_core::Selection::only_node(&card.id);
                scene.delete_selection();
                scene.selection = selection;
                scene.selection.retain_present(&scene.canvas);
            } else {
                scene.set_text(&card.id, &text);
            }
            scene.commit();
            if scene.is_dirty() {
                self.save_canvas(card.file, cx);
            }
        }
        if card.editor.read(cx).focus_handle_ref().is_focused(window) {
            window.focus(&self.tree_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn undo_canvas(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if self
            .canvas_scenes
            .get_mut(&file)
            .is_some_and(tft_app::canvas_core::Scene::undo)
        {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn redo_canvas(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if self
            .canvas_scenes
            .get_mut(&file)
            .is_some_and(tft_app::canvas_core::Scene::redo)
        {
            self.save_canvas(file, cx);
        }
        cx.notify();
    }

    pub(super) fn delete_canvas_selection(&mut self, file: NodeId, cx: &mut Context<Self>) {
        if self.canvas_saving.contains(&file) {
            return;
        }
        if let Some(scene) = self.canvas_scenes.get_mut(&file) {
            if !scene.selection.nodes.is_empty() || !scene.selection.edges.is_empty() {
                scene.begin();
                scene.delete_selection();
                scene.commit();
                self.save_canvas(file, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn move_canvas_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some((file, last)) = self.canvas_background_drag {
            let dx = (position.x - last.x).as_f32();
            let dy = (position.y - last.y).as_f32();
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                let viewport = self.canvas_viewports.entry(file).or_default();
                viewport.pan.0 += dx;
                viewport.pan.1 += dy;
                self.canvas_background_drag = Some((file, position));
                cx.notify();
            }
            return;
        }
        self.move_canvas_drag(position, cx);
    }

    pub(super) fn move_canvas_drag(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(drag) = self.canvas_drag.as_mut() else {
            return;
        };
        let dx = f64::from(position.x - drag.last.x) / drag.scale.max(0.001);
        let dy = f64::from(position.y - drag.last.y) / drag.scale.max(0.001);
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            return;
        }
        if let Some(scene) = self.canvas_scenes.get_mut(&drag.file) {
            if let Some(handle) = drag.resize_handle {
                scene.resize_node(&drag.node_id, handle, dx, dy);
                drag.last = position;
                cx.notify();
            } else {
                scene.move_selection(dx, dy);
                drag.last = position;
                cx.notify();
            }
        }
    }

    pub(super) fn finish_canvas_drag(&mut self, cx: &mut Context<Self>) {
        let was_panning = self.canvas_background_drag.take().is_some();
        let Some(drag) = self.canvas_drag.take() else {
            if was_panning {
                self.emit_workspace_state(cx);
                cx.notify();
            }
            return;
        };
        if let Some(scene) = self.canvas_scenes.get_mut(&drag.file) {
            scene.commit();
            if scene.is_dirty() {
                self.save_canvas(drag.file, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn save_canvas(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if !self.canvas_saving.insert(node) {
            return;
        }
        let Some(BackendObjectId::Drive(id)) = self.vault.backend(node) else {
            self.canvas_saving.remove(&node);
            self.canvas_errors
                .insert(node, "The canvas is not stored in Google Drive.".into());
            return;
        };
        let id = id.to_owned();
        let Some(scene) = self.canvas_scenes.get(&node) else {
            self.canvas_saving.remove(&node);
            return;
        };
        let contents = scene.to_json();
        let revision = self
            .vault
            .node(node)
            .and_then(|entry| entry.revision.clone());
        cx.spawn(async move |this, cx| {
            let result = tft_drive_web::write_file(&id, &contents, revision.as_deref()).await;
            this.update(cx, |this, cx| {
                this.canvas_saving.remove(&node);
                match result {
                    Ok(revision) => {
                        this.vault.set_revision(node, revision);
                        if let Some(scene) = this.canvas_scenes.get_mut(&node) {
                            scene.mark_saved();
                        }
                        this.canvas_errors.remove(&node);
                    }
                    Err(error) => {
                        this.canvas_errors.insert(node, error);
                    }
                }
                this.emit_workspace_state(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
