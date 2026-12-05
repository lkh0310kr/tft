use super::*;

impl WebWorkspace {
    pub(super) fn active_views(&self) -> &GroupViews {
        self.group_views
            .get(&self.model.active_group)
            .expect("every workspace group has its own views")
    }

    pub(super) fn install_embed_source(&self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let source = self.embed_source.clone();
        editor.update(cx, |editor, cx| {
            editor.set_vault(Some(source), document_render::BuildOptions::default(), cx);
        });
    }

    pub(super) fn active_editor(&self) -> &Entity<Editor> {
        &self.active_views().editor
    }

    pub(super) fn active_document_view(&self) -> &Entity<DocumentView> {
        &self.active_views().document_view
    }

    pub(super) fn sync_document_editors(
        &mut self,
        source: &Entity<Editor>,
        node: NodeId,
        path: &str,
        contents: &str,
        cx: &mut Context<Self>,
    ) {
        let source_id = source.entity_id();
        let mut peers = self
            .model
            .groups
            .iter()
            .filter_map(|group| {
                let tab = group.active()?;
                (tab.node == Some(node)).then(|| {
                    self.group_views
                        .get(&group.id)
                        .map(|views| views.editor.clone())
                })?
            })
            .collect::<Vec<_>>();
        peers.extend(self.preview_editors.iter().filter_map(|(depth, editing)| {
            self.file_previews
                .get(*depth)
                .and_then(Option::as_ref)
                .filter(|preview| preview.node == node)
                .map(|_| editing.editor.clone())
        }));
        for editor in peers {
            if editor.entity_id() == source_id {
                continue;
            }
            editor.update(cx, |editor, cx| {
                editor.set_workspace_document_preserving_selection(
                    path.to_owned(),
                    contents.to_owned(),
                    cx,
                );
            });
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the call carries every per-group view at this boundary"
    )]
    pub(super) fn register_group_views(
        &mut self,
        group_id: u64,
        editor: Entity<Editor>,
        document_view: Entity<DocumentView>,
        pdf: Entity<PdfView>,
        graph: Entity<GraphView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.group_views.insert(
            group_id,
            GroupViews {
                editor,
                document_view,
                pdf,
                graph,
            },
        );
        self.attach_group_view_subscriptions(group_id, window, cx);
    }

    pub(super) fn attach_group_view_subscriptions(
        &mut self,
        group_id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(views) = self.group_views.get(&group_id) else {
            return;
        };
        let editor = views.editor.clone();
        let document_view = views.document_view.clone();
        let editor_subscription = cx.subscribe(
            &editor,
            move |this, _, event: &tft_document_ui::editor::EditorEvent, cx| {
                if let tft_document_ui::editor::EditorEvent::Hover(hover) = event {
                    let path = this
                        .model
                        .group(group_id)
                        .and_then(|group| group.active())
                        .and_then(|tab| tab.path.clone())
                        .unwrap_or_default();
                    this.link_preview_hover(
                        hover.clone(),
                        path,
                        tft_app::page_preview::Source::Editor,
                        0,
                        cx,
                    );
                    return;
                }
                if let tft_document_ui::editor::EditorEvent::ContextMenu {
                    position,
                    selection,
                    selected,
                    link,
                } = event
                {
                    if this.model.group(group_id).is_some() {
                        let source_path = this
                            .model
                            .group(group_id)
                            .and_then(|group| group.active())
                            .and_then(|tab| tab.path.as_deref());
                        let link_path = link.as_ref().and_then(|target| match target {
                            document_render::LinkTarget::Internal(body) => {
                                let source_path = source_path?;
                                let resolver = vault_resolver(&this.vault);
                                tft_app::resolve_internal_link(&resolver, body, source_path)
                                    .path
                                    .filter(|path| this.vault.lookup(path).is_ok())
                            }
                            _ => None,
                        });
                        let drive_id = link_path.as_deref().and_then(|path| {
                            this.vault.lookup(path).ok().and_then(|node| {
                                this.vault.backend(node).and_then(|backend| match backend {
                                    BackendObjectId::Drive(id) => Some(id.clone()),
                                    BackendObjectId::Local(_) => None,
                                })
                            })
                        });
                        this.activate_group(group_id, cx);
                        this.file_tree_context_menu = None;
                        this.tab_context_menu = None;
                        this.editor_context_menu = Some(EditorContextMenu {
                            group_id,
                            editor: true,
                            position: *position,
                            selection: selection.clone(),
                            selected: *selected,
                            link: link.clone(),
                            link_path,
                            drive_id,
                        });
                        cx.notify();
                    }
                    return;
                }
                if matches!(event, tft_document_ui::editor::EditorEvent::Edited) {
                    let Some(node) = this
                        .model
                        .group(group_id)
                        .and_then(|group| group.active())
                        .and_then(|tab| tab.node)
                    else {
                        return;
                    };
                    // Programmatic document swaps can emit edits for a note
                    // whose body is still loading; its empty buffer is a
                    // placeholder, not user work.
                    if !this.loaded_texts.contains(&node) {
                        return;
                    }
                    let Some(editor) = this
                        .group_views
                        .get(&group_id)
                        .map(|views| views.editor.clone())
                    else {
                        return;
                    };
                    let contents = editor.read(cx).file_contents();
                    this.vault.set_text(node, contents.clone());
                    if let Some(path) = this.vault.path(node).map(str::to_owned) {
                        this.sync_document_editors(&editor, node, &path, &contents, cx);
                        this.upsert_search_document(node, path, contents.clone());
                        this.schedule_graph_rebuild(cx, false);
                    }
                    cx.emit(WebWorkspaceEvent::Edited { node, contents });
                    this.publish_test_state();
                    return;
                }
                let (target, new_tab) = match event {
                    tft_document_ui::editor::EditorEvent::OpenLink(target) => (target, false),
                    tft_document_ui::editor::EditorEvent::OpenLinkInNewTab(target) => {
                        (target, true)
                    }
                    _ => return,
                };
                match target {
                    document_render::LinkTarget::Internal(_)
                    | document_render::LinkTarget::Tag(_) => {
                        this.activate_group(group_id, cx);
                        this.pending_link_source = None;
                        this.pending_link = Some((target.clone(), new_tab));
                        cx.notify();
                    }
                    document_render::LinkTarget::External(url) => cx.open_url(url),
                    document_render::LinkTarget::Footnote(_) => {
                        this.activate_group(group_id, cx);
                        this.pending_link_source = None;
                        this.pending_link = Some((target.clone(), new_tab));
                        cx.notify();
                    }
                }
            },
        );
        let reading_subscription = cx.subscribe(
            &document_view,
            move |this, _, event: &DocumentEvent, cx| match event {
                DocumentEvent::ContextMenu { target, position } => {
                    let source_path = this
                        .model
                        .group(group_id)
                        .and_then(|group| group.active())
                        .and_then(|tab| tab.path.as_deref());
                    let link_path = match target {
                        document_render::LinkTarget::Internal(body) => {
                            source_path.and_then(|source| {
                                let resolver = vault_resolver(&this.vault);
                                tft_app::resolve_internal_link(&resolver, body, source)
                                    .path
                                    .filter(|path| this.vault.lookup(path).is_ok())
                            })
                        }
                        _ => None,
                    };
                    if let Some(link_path) = link_path {
                        let drive_id = this
                            .vault
                            .lookup(&link_path)
                            .ok()
                            .and_then(|node| this.vault.backend(node))
                            .and_then(|backend| match backend {
                                BackendObjectId::Drive(id) => Some(id.clone()),
                                BackendObjectId::Local(_) => None,
                            });
                        this.activate_group(group_id, cx);
                        this.file_tree_context_menu = None;
                        this.tab_context_menu = None;
                        this.editor_context_menu = Some(EditorContextMenu {
                            group_id,
                            editor: false,
                            position: *position,
                            selection: String::new(),
                            selected: false,
                            link: Some(target.clone()),
                            link_path: Some(link_path),
                            drive_id,
                        });
                        cx.notify();
                    }
                }
                DocumentEvent::Hover(hover) => {
                    let path = this
                        .model
                        .group(group_id)
                        .and_then(|group| group.active())
                        .and_then(|tab| tab.path.clone())
                        .unwrap_or_default();
                    this.link_preview_hover(
                        hover.clone(),
                        path,
                        tft_app::page_preview::Source::Reading,
                        0,
                        cx,
                    );
                }
                DocumentEvent::OpenLink(document_render::LinkTarget::Internal(target)) => {
                    this.activate_group(group_id, cx);
                    this.last_link_event = target.clone();
                    this.pending_link =
                        Some((document_render::LinkTarget::Internal(target.clone()), false));
                    cx.notify();
                }
                DocumentEvent::OpenLinkInNewTab(document_render::LinkTarget::Internal(target)) => {
                    this.activate_group(group_id, cx);
                    this.last_link_event = target.clone();
                    this.pending_link_source = None;
                    this.pending_link =
                        Some((document_render::LinkTarget::Internal(target.clone()), true));
                    cx.notify();
                }
                DocumentEvent::OpenLink(document_render::LinkTarget::External(url))
                | DocumentEvent::OpenLinkInNewTab(document_render::LinkTarget::External(url)) => {
                    cx.open_url(url);
                }
                DocumentEvent::OpenLink(document_render::LinkTarget::Footnote(number)) => {
                    if let Some(reader) = this
                        .group_views
                        .get(&group_id)
                        .map(|views| &views.document_view)
                    {
                        if let Some(offset) = reader
                            .read(cx)
                            .model()
                            .footnotes
                            .get(number.saturating_sub(1))
                            .copied()
                        {
                            reader.update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
                        }
                    }
                }
                DocumentEvent::OpenLink(document_render::LinkTarget::Tag(tag))
                | DocumentEvent::OpenLinkInNewTab(document_render::LinkTarget::Tag(tag)) => {
                    this.activate_group(group_id, cx);
                    this.pending_link_source = None;
                    this.pending_link =
                        Some((document_render::LinkTarget::Tag(tag.clone()), false));
                    cx.notify();
                }
                _ => {}
            },
        );
        let task_subscription =
            cx.subscribe(&document_view, move |this, _, event: &TaskToggled, cx| {
                this.activate_group(group_id, cx);
                this.toggle_task(&event.path, event.marker, cx)
            });
        let property_subscription = cx.subscribe(
            &document_view,
            move |this, _, event: &PropertyItemRemoved, cx| {
                this.activate_group(group_id, cx);
                this.remove_property_item(&event.path, &event.key, event.index, cx)
            },
        );
        let graph_view = views.graph.clone();
        // The view emits from inside its own `update`; defer the host work so
        // it does not borrow the same entity again while the event is running.
        let graph_subscription = cx.subscribe_in(
            &graph_view,
            window,
            move |_, _, event: &GraphEvent, window, cx| match event {
                GraphEvent::Open(path) => {
                    let path = path.clone();
                    cx.defer_in(window, move |this, window, cx| {
                        if let Ok(node) = this.vault.lookup(&path) {
                            this.activate_group(group_id, cx);
                            this.open(node, path, false, window, cx);
                        }
                    });
                }
                GraphEvent::Hover(hover) => {
                    let hover = hover.clone();
                    cx.defer_in(window, move |this, _, cx| match hover {
                        Some(hover) => {
                            let node = this.vault.lookup(&hover.path).ok();
                            this.file_tree_row_hover(
                                node,
                                hover.path,
                                true,
                                hover.anchor,
                                hover.modifiers,
                                tft_app::page_preview::Source::Graph,
                                cx,
                            );
                        }
                        None => {
                            this.hovered_preview_file = None;
                            this.arm_file_preview_hide(cx);
                        }
                    });
                }
                GraphEvent::Edited => {
                    cx.defer_in(window, move |this, _, cx| {
                        this.save_graph_for_group(group_id, cx);
                    });
                }
            },
        );
        self.group_subscriptions.insert(
            group_id,
            vec![
                editor_subscription,
                reading_subscription,
                task_subscription,
                property_subscription,
                graph_subscription,
            ],
        );
    }
}

impl WebWorkspace {
    /// Widgets bake Vault text into the editor's parse, so refresh the shared
    /// snapshot and reparse every editor after files or bodies change.
    pub(super) fn refresh_embed_source(&mut self, cx: &mut Context<Self>) {
        self.embed_source.refresh(&self.vault);
        let mut editors = self
            .group_views
            .values()
            .map(|views| views.editor.clone())
            .collect::<Vec<_>>();
        editors.extend(
            self.preview_editors
                .values()
                .map(|preview| preview.editor.clone()),
        );
        for editor in editors {
            self.install_embed_source(&editor, cx);
        }
    }
}
