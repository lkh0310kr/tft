use super::*;

impl WebWorkspace {
    pub fn current_document(&self, cx: &App) -> Option<(NodeId, String)> {
        let tab = self.state.model.active()?.active()?;
        let node = tab.node?;
        // The editor is deliberately empty while a lazy read is in flight;
        // that placeholder must never be written back to Drive.
        if !self.loaded_texts.contains(&node) {
            return None;
        }
        let editor = self.active_editor().read(cx);
        // A rename can move the tab before the editor's name follows; writing
        // then would save under the wrong identity, so wait for them to agree.
        if tab
            .path
            .as_deref()
            .is_some_and(|path| editor.name.as_ref() != path)
        {
            return None;
        }
        Some((node, editor.file_contents()))
    }

    pub fn current_path(&self) -> Option<&str> {
        self.state.model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| tab.path.as_deref())
    }

    pub(super) fn folder_needs_load(&self, node: NodeId) -> bool {
        self.vault.children(node).is_empty() && !self.loaded_folders.contains(&node)
    }

    pub(super) fn request_folder_children(
        &mut self,
        node: NodeId,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        if self.loaded_folders.contains(&node) {
            return;
        }
        if self.requested_folders.insert(node) {
            self.loading_folders.insert(node);
            cx.emit(WebWorkspaceEvent::FolderChildrenRequested {
                node,
                path: path.to_string(),
            });
        }
    }

    pub fn folder_drive_id(&self, node: NodeId) -> Option<String> {
        match self.vault.backend(node)? {
            BackendObjectId::Drive(id) => Some(id.clone()),
            BackendObjectId::Local(_) => None,
        }
    }

    pub fn folder_children_failed(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.requested_folders.remove(&node);
        self.loading_folders.remove(&node);
        cx.notify();
    }

    pub fn note_text_failed(&mut self, node: NodeId, cx: &mut Context<Self>) {
        self.requested_text.remove(&node);
        self.loaded_texts.remove(&node);
        // `open` may have stored an empty placeholder; clear it so clicking
        // the file again actually retries the Drive read.
        self.vault.clear_text(node);
        cx.notify();
    }

    pub fn has_text(&self, node: NodeId) -> bool {
        self.loaded_texts.contains(&node)
    }

    pub(super) fn request_note_text(&mut self, node: NodeId, path: &str, cx: &mut Context<Self>) {
        if self.has_text(node) {
            self.requested_text.remove(&node);
            return;
        }
        if self.requested_text.insert(node) {
            cx.emit(WebWorkspaceEvent::NoteTextRequested {
                node,
                path: path.to_string(),
            });
            cx.notify();
        }
    }

    pub fn set_vault_name(&mut self, name: String, cx: &mut Context<Self>) {
        if self.vault_name != name {
            self.vault_name = name;
            cx.notify();
        }
    }

    pub fn set_drive_controls(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.drive_controls != enabled {
            self.drive_controls = enabled;
            cx.notify();
        }
    }

    pub fn mark_saved(&mut self, node: NodeId, contents: String, cx: &mut Context<Self>) {
        if !self
            .vault
            .text(node)
            .is_some_and(|latest| latest.as_str() == contents)
        {
            return;
        }
        self.vault.set_text(node, contents.clone());
        let editors = self.state.model
            .groups
            .iter()
            .filter(|group| group.active().and_then(|tab| tab.node) == Some(node))
            .filter_map(|group| self.group_views.get(&group.id))
            .map(|views| views.editor.clone())
            .collect::<Vec<_>>();
        for editor in editors {
            editor.update(cx, |editor, cx| {
                if editor.matches_file(&contents) {
                    editor.mark_saved(&contents);
                }
                cx.notify();
            });
        }
        for editing in self.preview_editors.values() {
            editing.editor.update(cx, |editor, cx| {
                if editor.matches_file(&contents) {
                    editor.mark_saved(&contents);
                }
                cx.notify();
            });
        }
    }
}

impl WebWorkspace {
    /// Applies a background refresh of a note body. If any pane showing it has
    /// unsaved edits, keep the user's buffer (and the Vault text it belongs
    /// to) untouched.
    pub fn ingest_text_background(
        &mut self,
        node: NodeId,
        path: String,
        contents: String,
        cx: &mut Context<Self>,
    ) {
        let dirty = self.state.model.groups.iter().any(|group| {
            group.active().and_then(|tab| tab.node) == Some(node)
                && self
                    .group_views
                    .get(&group.id)
                    .is_some_and(|views| views.editor.read(cx).is_dirty())
        });
        if dirty {
            return;
        }
        self.ingest_text(node, path, contents, cx);
    }

    /// Best-effort text stream: read a note before the user opens it so the
    /// local search index fills in without blocking the tree.
    pub fn ingest_text(
        &mut self,
        node: NodeId,
        path: String,
        contents: String,
        cx: &mut Context<Self>,
    ) {
        let requested = self.requested_text.remove(&node);
        self.loaded_texts.insert(node);
        self.vault.set_text(node, contents.clone());
        // The note may have been renamed while its body was in flight, so the
        // path captured at request time can be stale. Deliver by node and use
        // the tab's current path; keying on the old path would leave the pane
        // on an empty placeholder that `current_document` then treats as the
        // real body, and a save would overwrite the note with nothing.
        let current_path = self
            .vault
            .path(node)
            .map(str::to_owned)
            .unwrap_or(path);
        self.upsert_search_document(node, current_path.clone(), contents.clone());
        let targets = self
            .state
            .model
            .groups
            .iter()
            .filter_map(|group| {
                let tab = group.active()?;
                (tab.node == Some(node)).then(|| {
                    (
                        group.id,
                        tab.path.clone().unwrap_or_else(|| current_path.clone()),
                        group.id == self.state.model.active_group,
                    )
                })
            })
            .collect::<Vec<_>>();
        for (group_id, path, is_active) in targets {
            let Some(views) = self.group_views.get(&group_id) else {
                continue;
            };
            let editor = views.editor.clone();
            let editor_is_dirty = editor.read(cx).is_dirty();
            if editor_is_dirty && !is_active {
                // Never clobber a split the user is editing.
                continue;
            }
            if is_active && !(requested || !editor_is_dirty) {
                continue;
            }
            editor.update(cx, |editor, cx| {
                editor.set_workspace_document(path.clone(), contents.clone(), cx)
            });
        }
        self.refresh_embed_source(cx);
                cx.notify();
    }

    /// Applies one folder's direct children fetched on expansion.
    pub fn add_folder_children(
        &mut self,
        parent: NodeId,
        path: &str,
        scanned: Vec<tft_app::ScannedNode>,
        cx: &mut Context<Self>,
    ) {
        self.requested_folders.remove(&parent);
        self.loading_folders.remove(&parent);
        self.loaded_folders.insert(parent);
        self.vault.apply_partial_scan(scanned);
        self.refresh_embed_source(cx);
        let mut tree = FileTree::from_vault_sorted(&self.vault, self.tree.sort());
        tree.preserve_view_from(&self.tree);
        if tree.is_collapsed(path) {
            tree.toggle(path);
        }
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        cx.notify();
        self.publish_test_state();
        self.emit_workspace_state(cx);
    }

    /// Keeps the Vault's revision in step with a Drive write. The entries
    /// table and the Vault are two views of the same file; a later folder
    /// refresh must not put the pre-save etag back.
    pub fn set_file_revision(&mut self, node: NodeId, revision: Option<String>) {
        self.vault.set_revision(node, revision);
    }

    /// Every Drive file currently known to the lazy vault, for the host's
    /// file-operation table.
    pub fn drive_entries(&self) -> Vec<tft_drive_web::IndexedFile> {
        self.vault
            .file_ids()
            .into_iter()
            .filter_map(|(node, file)| {
                let BackendObjectId::Drive(id) = self.vault.backend(node)? else {
                    return None;
                };
                Some(tft_drive_web::IndexedFile {
                    node,
                    path: file.path,
                    kind: file.kind,
                    id: id.clone(),
                    etag: self.vault.node(node).and_then(|node| node.revision.clone()),
                })
            })
            .collect()
    }

    /// The Drive identity for one file. A lazily restored tab can be opened
    /// before its folder row was expanded, so the host's entries table may
    /// lag behind the Vault model.
    pub fn drive_entry(&self, node: NodeId) -> Option<tft_drive_web::IndexedFile> {
        let BackendObjectId::Drive(id) = self.vault.backend(node)? else {
            return None;
        };
        let file = self
            .vault
            .file_ids()
            .into_iter()
            .find_map(|(candidate, file)| (candidate == node).then_some(file))?;
        Some(tft_drive_web::IndexedFile {
            node,
            path: file.path,
            kind: file.kind,
            id: id.clone(),
            etag: self.vault.node(node).and_then(|node| node.revision.clone()),
        })
    }

    /// Drive identity for any node, including a folder. Folder rows are not
    /// part of the host's file-entry table, but Drive trashes them the same
    /// way.
    pub fn drive_object_at(&self, path: &str) -> Option<(NodeId, String)> {
        let node = self.vault.lookup(path).ok()?;
        let BackendObjectId::Drive(id) = self.vault.backend(node)? else {
            return None;
        };
        Some((node, id.clone()))
    }

    /// The active note's text, when a restored tab references a note whose
    /// body has not streamed in yet.
    pub fn active_missing_text(&self) -> Option<(NodeId, String)> {
        let tab = self.state.model.active()?.active()?;
        let node = tab.node?;
        let path = tab.path.clone()?;
        let is_markdown = matches!(
            self.vault.node(node).map(|entry| &entry.kind),
            Some(NodeKind::File(meta)) if meta.kind == tft_formats::FileKind::Markdown
        );
        (is_markdown && !self.has_text(node)).then_some((node, path))
    }

    /// The Drive object id behind the active tab, for the actions that hand
    /// the document to Google Drive (open in Drive, open with the default app).
    pub(super) fn active_drive_id(&self) -> Option<String> {
        let node = self.state.model.active()?.active()?.node?;
        match self.vault.backend(node)? {
            BackendObjectId::Drive(id) => Some(id.clone()),
            BackendObjectId::Local(_) => None,
        }
    }
}
