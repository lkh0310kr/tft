use super::*;

impl WebWorkspace {
    pub(super) fn follow_link(
        &mut self,
        node: NodeId,
        path: String,
        offset: Option<usize>,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let group_id = self.model.active_group;
        let active_tab = self
            .model
            .group(group_id)
            .and_then(|group| group.active())
            .map(|tab| (tab.mode, tab.pinned, tab.path.clone(), tab.node));
        let open_in_new_tab = tft_app::workspace::linked_note_opens_new_tab(
            active_tab
                .as_ref()
                .map_or(ViewMode::default_editing(), |tab| tab.0),
            active_tab.as_ref().is_some_and(|tab| tab.1),
            active_tab.as_ref().and_then(|tab| tab.2.as_deref()),
            &path,
            new_tab,
        );
        if open_in_new_tab {
            self.open(node, path, true, window, cx);
        } else {
            let graph_previous_mode = active_tab.as_ref().and_then(|tab| {
                (tab.0 == ViewMode::Graph)
                    .then(|| self.graph_previous_modes.get(&group_id))
                    .flatten()
                    .filter(|(node, previous_path, _)| *node == tab.3 && previous_path == &tab.2)
                    .map(|(_, _, mode)| *mode)
            });
            let mode = ViewMode::markdown_document_mode(
                graph_previous_mode.or_else(|| active_tab.as_ref().map(|tab| tab.0)),
            );
            self.stash_group_view_state(group_id, cx);
            self.model.navigate_node(group_id, node, path.clone(), mode);
            self.graph_previous_modes.remove(&group_id);
            self.radial_tree_active.remove(&group_id);
            let text = document_text(&self.vault, node);
            self.active_editor().update(cx, |editor, cx| {
                editor.set_workspace_document(path, text, mode, cx)
            });
            if mode.is_editing() {
                self.focus_editor(window, cx);
            } else {
                self.refresh_reading(cx);
            }
        }
        if let Some(offset) = offset {
            self.active_editor().update(cx, |editor, cx| {
                editor.reveal_offset(offset, cx);
            });
            self.active_reading()
                .update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
            let focus = self.active_reading().read(cx).focus_handle(cx);
            window.focus(&focus, cx);
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn follow_link_target(
        &mut self,
        target: reading::LinkTarget,
        new_tab: bool,
        source_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source_path =
            source_override.unwrap_or_else(|| self.current_path().unwrap_or_default().to_owned());
        let resolver = vault_resolver(&self.vault);
        match tft_app::resolve_link_navigation(&resolver, &target, &source_path) {
            tft_app::LinkNavigation::Internal(resolved) => {
                if let Some(path) = resolved.path {
                    let offset = self.link_subpath_offset(&path, resolved.link.subpath.as_ref());
                    if let Ok(node) = self.vault.lookup(&path) {
                        self.follow_link(node, path, offset, new_tab, window, cx);
                    }
                } else if !resolved.link.path.is_empty()
                    && !matches!(
                        tft_formats::FileKind::from_path(resolved.link.path),
                        tft_formats::FileKind::Image
                            | tft_formats::FileKind::Audio
                            | tft_formats::FileKind::Video
                            | tft_formats::FileKind::Pdf
                    )
                {
                    let kind = tft_formats::FileKind::from_path(resolved.link.path);
                    let kind = if kind == tft_formats::FileKind::Canvas {
                        kind
                    } else {
                        tft_formats::FileKind::Markdown
                    };
                    let mut parent = self.new_note_parent_for(&source_path);
                    let mut name = resolved.link.path.to_owned();
                    let mut can_create = true;
                    if let Some((folder, file_name)) = name.rsplit_once('/') {
                        let is_folder = self.vault.lookup(folder).ok().is_some_and(|node| {
                            matches!(
                                self.vault.node(node).map(|entry| &entry.kind),
                                Some(NodeKind::Folder)
                            )
                        });
                        if !is_folder {
                            can_create = false;
                        } else {
                            parent = folder.to_owned();
                            name = file_name.to_owned();
                        }
                    }
                    if can_create {
                        // The link is followed from `render` (the pending link
                        // is consumed there). Opening the create prompt inside
                        // that pass re-enters the host's render, so hand the
                        // mutation to GPUI's post-render queue.
                        cx.defer_in(window, move |this, _, cx| {
                            if new_tab {
                                this.new_tab(cx);
                            }
                            cx.emit(WebWorkspaceEvent::CreateFileFromLink {
                                parent,
                                name,
                                kind,
                            });
                        });
                    }
                }
            }
            tft_app::LinkNavigation::External(url) => cx.open_url(url),
            tft_app::LinkNavigation::Tag(tag) => {
                self.show_search(&format!("tag:#{tag}"), window, cx)
            }
            tft_app::LinkNavigation::Footnote(number) => {
                let offset = self
                    .active_reading()
                    .read(cx)
                    .model()
                    .footnotes
                    .get(number.saturating_sub(1))
                    .copied();
                if let Some(offset) = offset {
                    let reading_mode = self
                        .model
                        .active()
                        .and_then(|group| group.active())
                        .is_some_and(|tab| tab.mode == ViewMode::Reading);
                    if reading_mode {
                        self.active_reading()
                            .update(cx, |reader, cx| reader.scroll_to_offset(offset, cx));
                    } else {
                        self.active_editor()
                            .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
                    }
                }
            }
        }
    }

    pub(super) fn link_subpath_offset(
        &self,
        path: &str,
        subpath: Option<&tft_markdown::Subpath<'_>>,
    ) -> Option<usize> {
        let document = self
            .search_documents
            .iter()
            .find(|document| document.path == path)?;
        tft_app::subpath_offset(&document.metadata, subpath?)
    }

    pub(super) fn new_note_parent_for(&self, source_path: &str) -> String {
        match self.app_config.new_file_location.as_deref() {
            Some("current") => source_path
                .rsplit_once('/')
                .map(|(parent, _)| parent.to_owned())
                .unwrap_or_default(),
            Some("folder") => {
                let path = self
                    .app_config
                    .new_file_folder_path
                    .as_deref()
                    .unwrap_or_default()
                    .trim_matches('/')
                    .replace('\\', "/");
                if self.vault.lookup(&path).ok().is_some_and(|node| {
                    matches!(
                        self.vault.node(node).map(|entry| &entry.kind),
                        Some(NodeKind::Folder)
                    )
                }) {
                    path
                } else {
                    String::new()
                }
            }
            _ => String::new(),
        }
    }

}
