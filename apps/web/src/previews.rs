use super::*;

impl WebWorkspace {
    #[allow(
        clippy::too_many_arguments,
        reason = "the hover call carries the row, anchor and modifiers"
    )]
    pub(super) fn file_tree_row_hover(
        &mut self,
        node: Option<NodeId>,
        path: String,
        over: bool,
        anchor: Bounds<Pixels>,
        modifiers: gpui::Modifiers,
        source: tft_app::page_preview::Source,
        cx: &mut Context<Self>,
    ) {
        let requires_mod = tft_app::page_preview::requires_mod(source, &self.page_preview_config);
        if over {
            let Some(node) = node.filter(|node| {
                self.vault.node(*node).is_some()
                    && tft_app::page_preview::is_previewable(&path)
            }) else {
                return;
            };
            let preview = WebFilePreview {
                node,
                path,
                anchor,
                offset: None,
                depth: 0,
            };
            self.hovered_preview_file = Some((preview.clone(), requires_mod));
            self.hovered_preview_link = None;
            let policy = tft_app::page_preview::PreviewPolicy::new(WEB_PREVIEW_POOL_SIZE);
            if policy.gesture_allows(source, requires_mod, modifiers.secondary()) {
                self.schedule_web_file_preview(preview, cx);
            } else {
                self.arm_file_preview_hide(cx);
            }
            return;
        }
        self.hovered_preview_file = None;
        self.cancel_pending_file_preview();

        let matches_current = self.preview_stack.pending
            .as_ref()
            .is_some_and(|item| item.path == path)
            || self.preview_stack.shown
                .iter()
                .flatten()
                .any(|item| item.path == path);
        if matches_current {
            self.arm_file_preview_hide(cx);
        }
    }

    pub(super) fn link_preview_hover(
        &mut self,
        hover: Option<document_render::LinkHover>,
        source_path: String,
        source: tft_app::page_preview::Source,
        depth: usize,
        cx: &mut Context<Self>,
    ) {
        let requires_mod = tft_app::page_preview::requires_mod(source, &self.page_preview_config);
        let Some(hover) = hover else {
            self.hovered_preview_link = None;
            self.cancel_pending_file_preview();
            self.arm_file_preview_hide(cx);
            return;
        };
        self.hovered_preview_file = None;
        self.hovered_preview_link = Some((hover.clone(), source_path.clone(), source, depth));
        let policy = tft_app::page_preview::PreviewPolicy::new(WEB_PREVIEW_POOL_SIZE);
        if !policy.depth_allows(depth) {
            self.arm_file_preview_hide(cx);
            return;
        }
        let document_render::LinkTarget::Internal(body) = hover.target else {
            self.arm_file_preview_hide(cx);
            return;
        };
        if !policy.gesture_allows(source, requires_mod, hover.modifiers.secondary()) {
            self.arm_file_preview_hide(cx);
            return;
        }
        let resolver = vault_resolver(&self.vault);
        let resolved = tft_app::resolve_internal_link(&resolver, &body, &source_path);
        let Some(path) = resolved.path else {
            self.arm_file_preview_hide(cx);
            return;
        };
        let Ok(node) = self.vault.lookup(&path) else {
            self.arm_file_preview_hide(cx);
            return;
        };
        if !tft_app::page_preview::is_previewable(&path) {
            self.arm_file_preview_hide(cx);
            return;
        }
        let offset = self.link_subpath_offset(&path, resolved.link.subpath.as_ref());
        self.schedule_web_file_preview(
            WebFilePreview {
                node,
                path,
                anchor: hover.anchor,
                offset,
                depth,
            },
            cx,
        );
    }

    pub(super) fn file_preview_modifiers_changed(
        &mut self,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        if modifiers.secondary() {
            if let Some((mut hover, source_path, source, depth)) = self.hovered_preview_link.clone()
            {
                hover.modifiers = modifiers;
                self.link_preview_hover(Some(hover), source_path, source, depth, cx);
            } else if let Some((preview, requires_mod)) = self.hovered_preview_file.clone() {
                if requires_mod {
                    self.schedule_web_file_preview(preview, cx);
                }
            }
        }
    }

    pub(super) fn edit_file_preview(
        &mut self,
        depth: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview_editors.contains_key(&depth) {
            return;
        }
        let Some(preview) = self.preview_stack.shown
            .get(depth)
            .and_then(Option::as_ref)
            .cloned()
        else {
            return;
        };
        let text = document_text(&self.vault, preview.node);
        let editor = cx.new(|cx| Editor::new(window, cx));
        self.install_embed_source(&editor, cx);
        editor.update(cx, |editor, cx| {
            editor.set_text(preview.path.clone(), text, cx);
        });
        let settings = tft_app::editor_settings::EditorSettings::preview(
            &tft_app::editor_settings::EditorSettings::default_for(self.property_types.clone()),
        );
        tft_app::editor_settings::apply(&editor, &settings, cx);
        let subscription = cx.subscribe(
            &editor,
            move |this, editor, event: &tft_document_ui::editor::EditorEvent, cx| {
                this.preview_editor_event(depth, &editor, event, cx)
            },
        );
        self.preview_editors.insert(
            depth,
            WebPreviewEditor {
                editor: editor.clone(),
                _subscription: subscription,
            },
        );
        window.focus(&editor.focus_handle(cx), cx);
        place_web_preview_caret(editor.downgrade(), position, 4, window);
        cx.notify();
    }

    pub(super) fn preview_editor_event(
        &mut self,
        depth: usize,
        editor: &Entity<Editor>,
        event: &tft_document_ui::editor::EditorEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(preview) = self.preview_stack.shown.get(depth).and_then(Option::as_ref) else {
            return;
        };
        let path = preview.path.clone();
        let node = preview.node;
        match event {
            tft_document_ui::editor::EditorEvent::PropertyTypeAssigned { key, ty } => {
                self.assign_property_type(key.clone(), *ty, cx)
            }
            tft_document_ui::editor::EditorEvent::Edited => {
                let contents = editor.read(cx).file_contents();
                self.vault.set_text(node, contents.clone());
                self.sync_document_editors(editor, node, &path, &contents, cx);
                self.upsert_search_document(node, path, contents.clone());
                                cx.emit(WebWorkspaceEvent::Edited { node, contents });
                self.publish_test_state();
                cx.notify();
            }
            tft_document_ui::editor::EditorEvent::Hover(hover) => self.link_preview_hover(
                hover.clone(),
                path,
                tft_app::page_preview::Source::Editor,
                depth + 1,
                cx,
            ),
            tft_document_ui::editor::EditorEvent::OpenLink(target)
            | tft_document_ui::editor::EditorEvent::OpenLinkInNewTab(target) => {
                let new_tab = matches!(
                    event,
                    tft_document_ui::editor::EditorEvent::OpenLinkInNewTab(_)
                );
                match target {
                    document_render::LinkTarget::External(url) => cx.open_url(url),
                    _ => {
                        self.hide_file_preview(cx);
                        self.pending_link_source = Some(path);
                        self.pending_link = Some((target.clone(), new_tab));
                        cx.notify();
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn flush_preview_editors_from(&mut self, depth: usize, cx: &mut Context<Self>) {
        let dirty = self
            .preview_editors
            .iter()
            .filter(|(preview_depth, _)| **preview_depth >= depth)
            .filter_map(|(preview_depth, editing)| {
                let preview = self.preview_stack.shown.get(*preview_depth)?.as_ref()?;
                let editor = editing.editor.clone();
                editor.read(cx).is_dirty().then(|| {
                    (
                        preview.node,
                        preview.path.clone(),
                        editor.read(cx).file_contents(),
                        editor,
                    )
                })
            })
            .collect::<Vec<_>>();
        for (node, path, contents, editor) in dirty {
            self.vault.set_text(node, contents.clone());
            self.sync_document_editors(&editor, node, &path, &contents, cx);
            self.upsert_search_document(node, path, contents.clone());
                        cx.emit(WebWorkspaceEvent::Edited { node, contents });
        }
        self.preview_editors
            .retain(|preview_depth, _| *preview_depth < depth);
    }

    pub(super) fn schedule_web_file_preview(
        &mut self,
        pending: WebFilePreview,
        cx: &mut Context<Self>,
    ) {
        self.preview_stack.schedule.cancel();
        self.file_preview_pointer_over.truncate(pending.depth + 1);
        while self.file_preview_pointer_over.len() < WEB_PREVIEW_POOL_SIZE {
            self.file_preview_pointer_over.push(false);
        }
        for pointer_over in self
            .file_preview_pointer_over
            .iter_mut()
            .skip(pending.depth)
        {
            *pointer_over = false;
        }
        self.flush_preview_editors_from(pending.depth, cx);
        for preview in self.preview_stack.shown.iter_mut().skip(pending.depth) {
            *preview = None;
        }
        let generation = self.preview_stack.schedule.show_generation();
        self.preview_stack.pending = Some(pending.clone());
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(tft_app::page_preview::SHOW_DELAY)
                .await;
            this.update(cx, |this, cx| {
                if !this.preview_stack.schedule.show_is(generation)
                    || this.preview_stack.pending.as_ref().is_none_or(|item| {
                        item.node != pending.node
                            || item.path != pending.path
                            || item.depth != pending.depth
                    })
                {
                    return;
                }
                let text = document_text(&this.vault, pending.node);
                let source = VaultEmbedSource::new(&this.vault);
                let model = document_render::build_with(
                    &pending.path,
                    &text,
                    &source,
                    document_render::BuildOptions::default(),
                );
                let Some(reader) = this.file_preview_views.get(pending.depth).cloned() else {
                    return;
                };
                reader.update(cx, |reader, cx| {
                    reader.set_note(Some(pending.path.clone()), model, cx);
                    if let Some(offset) = pending.offset {
                        reader.scroll_to_offset(offset, cx);
                    }
                });
                if let Some(preview) = this.preview_stack.shown.get_mut(pending.depth) {
                    *preview = Some(pending.clone());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn file_preview_popup_hover(
        &mut self,
        depth: usize,
        over: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(pointer_over) = self.file_preview_pointer_over.get_mut(depth) {
            *pointer_over = over;
        }
        if over {
            self.preview_stack.schedule.begin_hide();
        } else {
            self.arm_file_preview_hide(cx);
        }
    }

    pub(super) fn hide_file_preview(&mut self, cx: &mut Context<Self>) {
        self.preview_stack.schedule.cancel();
        self.flush_preview_editors_from(0, cx);
        self.preview_stack.pending = None;
        self.preview_stack.shown.fill(None);
        self.hovered_preview_link = None;
        self.hovered_preview_file = None;
        self.file_preview_pointer_over.fill(false);
        cx.notify();
    }

    pub(super) fn close_file_preview_from(&mut self, depth: usize, cx: &mut Context<Self>) {
        self.flush_preview_editors_from(depth, cx);
        for preview in self.preview_stack.shown.iter_mut().skip(depth) {
            *preview = None;
        }
        for pointer_over in self.file_preview_pointer_over.iter_mut().skip(depth) {
            *pointer_over = false;
        }
        if self.preview_stack.pending
            .as_ref()
            .is_some_and(|pending| pending.depth >= depth)
        {
            self.preview_stack.schedule.invalidate_show();
            self.preview_stack.pending = None;
        }
        cx.notify();
    }

    /// A hover that has already left must not let its show timer fire. The
    /// pending slot and generation are the show timer's guard.
    pub(super) fn cancel_pending_file_preview(&mut self) {
        if self.preview_stack.pending.is_some() {
            self.preview_stack.schedule.invalidate_show();
            self.preview_stack.pending = None;
        }
    }

    pub(super) fn arm_file_preview_hide(&mut self, cx: &mut Context<Self>) {
        let generation = self.preview_stack.schedule.begin_hide();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(tft_app::page_preview::HIDE_DELAY)
                .await;
            this.update(cx, |this, cx| {
                if !this.preview_stack.schedule.hide_is(generation) {
                    return;
                }
                let pending_depth = this.preview_stack.pending
                    .as_ref()
                    .map_or(0, |pending| pending.depth);
                let layers = (0..WEB_PREVIEW_POOL_SIZE)
                    .map(|depth| tft_app::page_preview::PreviewLayer {
                        over: this
                            .file_preview_pointer_over
                            .get(depth)
                            .copied()
                            .unwrap_or(false),
                        editing: this.preview_editors.contains_key(&depth),
                        pending: this.preview_stack.pending
                            .as_ref()
                            .is_some_and(|pending| pending.depth == depth),
                    })
                    .collect::<Vec<_>>();
                let keep = tft_app::page_preview::kept_layers(&layers, pending_depth);
                if keep == 0 {
                    this.preview_stack.schedule.invalidate_show();
                    this.preview_stack.pending = None;
                    this.preview_stack.shown.fill(None);
                } else {
                    this.flush_preview_editors_from(keep, cx);
                    for preview in this.preview_stack.shown.iter_mut().skip(keep) {
                        *preview = None;
                    }
                    for over in this.file_preview_pointer_over.iter_mut().skip(keep) {
                        *over = false;
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
