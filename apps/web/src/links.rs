use super::*;
use tft_app::PaneKind;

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
        let group_id = self.state.model.active_group;
        let active_tab = self.state.model
            .group(group_id)
            .and_then(|group| group.active())
            .map(|tab| (tab.mode, tab.pinned, tab.path.clone(), tab.node));
        let open_in_new_tab = tft_app::workspace::linked_note_opens_new_tab(
            active_tab
                .as_ref()
                .and_then(|tab| plugins::spec(tab.0))
                .is_some_and(|spec| spec.opens_links_new_tab),
            active_tab.as_ref().is_some_and(|tab| tab.1),
            active_tab.as_ref().and_then(|tab| tab.2.as_deref()),
            &path,
            new_tab,
        );
        if open_in_new_tab {
            self.open(node, path, true, window, cx);
        } else if self.current_path() == Some(path.as_str()) {
            // A heading link inside the note it points at scrolls, as Desktop
            // does, instead of writing the same note into history again.
        } else {
            let mode = PaneKind::EDITOR;
            self.stash_group_view_state(group_id, cx);
            self.state.model.navigate_node(group_id, node, path.clone(), mode);
            // The body may not have streamed from Drive yet, and the target
            // may be a PDF/image. sync_group_document requests/loads the
            // right view instead of mounting an empty editor.
            self.sync_group_document(group_id, cx);
            self.focus_editor(window, cx);
        }
        if let Some(offset) = offset {
            self.active_editor().update(cx, |editor, cx| {
                editor.reveal_offset(offset, cx);
            });
        }
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    pub(super) fn follow_link_target(
        &mut self,
        target: document_render::LinkTarget,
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
                    let parent = self.new_note_parent_for(&source_path);
                    let Some(path) = tft_app::file_actions::linked_note_path(
                        resolved.link.path,
                        &parent,
                        tft_formats::FileKind::Markdown,
                    ) else {
                        return;
                    };
                    // The link is followed from `render` (the pending link is
                    // consumed there). Creating the folders and note inside
                    // that pass re-enters the host's render, so hand the
                    // mutation to GPUI's post-render queue.
                    cx.defer_in(window, move |this, window, cx| {
                        if new_tab {
                            this.new_tab(window, cx);
                        }
                        cx.emit(WebWorkspaceEvent::CreateLinkPathRequested {
                            path,
                            kind: tft_formats::FileKind::Markdown,
                        });
                    });
                }
            }
            tft_app::LinkNavigation::External(url) => cx.open_url(url),
            tft_app::LinkNavigation::Tag(tag) => {
                self.show_search(&format!("tag:#{tag}"), window, cx)
            }
            tft_app::LinkNavigation::Footnote(number) => {
                let path = self.current_path().unwrap_or_default();
                let text = self.active_editor().read(cx).file_contents();
                let source = VaultEmbedSource::new(&self.vault);
                let model = document_render::build_with(
                    path,
                    &text,
                    &source,
                    document_render::BuildOptions::default(),
                );
                if let Some(offset) = model.footnotes.get(number.saturating_sub(1)).copied() {
                    self.active_editor()
                        .update(cx, |editor, cx| editor.reveal_offset(offset, cx));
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
        tft_app::file_actions::new_note_folder(
            self.app_config.new_file_location.as_deref(),
            self.app_config.new_file_folder_path.as_deref(),
            source_path,
            |path| self.path_is_folder(path),
        )
    }
}
