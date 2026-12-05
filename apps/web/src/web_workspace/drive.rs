use super::*;

impl WebWorkspace {
    pub fn can_create_note(&self, parent_path: &str, name: &str) -> Result<(), String> {
        let parent = self
            .vault
            .lookup(parent_path)
            .map_err(|_| format!("Folder not found: {parent_path}"))?;
        if !matches!(
            self.vault.node(parent).map(|node| &node.kind),
            Some(NodeKind::Folder)
        ) {
            return Err(format!("Not a folder: {parent_path}"));
        }
        self.vault
            .validate_new_child_name(parent, name)
            .map_err(|error| match error {
                tft_app::RenameError::InvalidName => format!("Invalid file name: {name}"),
                tft_app::RenameError::DestinationExists => {
                    format!("A file or folder named {name} already exists.")
                }
                _ => "The Vault root is unavailable.".into(),
            })
    }

    pub fn drive_folder_id(&self, path: &str) -> Option<String> {
        let node = self.vault.lookup(path).ok()?;
        if !matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::Folder)
        ) {
            return None;
        }
        match self.vault.backend(node)? {
            BackendObjectId::Drive(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub fn move_destination_suggestions(&self, path: &str) -> Option<Vec<String>> {
        let node = self.vault.lookup(path).ok()?;
        if !matches!(
            self.vault.node(node).map(|node| &node.kind),
            Some(NodeKind::File(_))
        ) {
            return None;
        }
        let parent = path
            .rsplit_once('/')
            .map(|(parent, _)| parent)
            .unwrap_or("");
        let own_prefix = format!("{path}/");
        let mut suggestions = vec!["/".to_owned()];
        suggestions.extend(self.vault.folders().into_iter().filter(|folder| {
            folder != path && !folder.starts_with(&own_prefix) && folder != parent
        }));
        if parent.is_empty() {
            suggestions.remove(0);
        }
        Some(suggestions)
    }

    pub fn drive_file_id(&self, path: &str) -> Option<String> {
        let node = self.vault.lookup(path).ok()?;
        match self.vault.backend(node)? {
            BackendObjectId::Drive(id) => Some(id.clone()),
            _ => None,
        }
    }

    pub fn always_update_links(&self) -> bool {
        self.app_config.always_update_links.unwrap_or(false)
    }

    pub fn plan_drive_rename(
        &self,
        from: &str,
        to: &str,
    ) -> Result<Vec<tft_cache::Rewrite>, String> {
        let snapshot = tft_app::vault::VaultSnapshot::new(self.vault.files(), self.vault.folders());
        snapshot
            .check_rename(from, to)
            .map_err(|error| format!("Cannot rename {from}: {error:?}"))?;
        let renames = vec![(from.to_owned(), to.to_owned())];
        let paths = self
            .vault
            .files()
            .into_iter()
            .map(|file| file.path)
            .collect::<Vec<_>>();
        let resolver = LinkResolver::new(paths);
        let cache = tft_cache::MetadataCache::new(
            resolver,
            self.search_documents
                .iter()
                .map(|document| (document.path.clone(), document.metadata.clone())),
        );
        let rewrites = cache.plan_rename_rewrites(
            &renames,
            tft_cache::LinkFormat::from_config(self.app_config.new_link_format.as_deref()),
            &|path| {
                self.vault
                    .lookup(path)
                    .ok()
                    .map(|node| document_text(&self.vault, node))
            },
        );
        Ok(rewrites)
    }

    pub fn plan_heading_rename(
        &self,
        path: &str,
        line: u32,
        name: &str,
        own_text: &str,
    ) -> Option<tft_cache::HeadingRename> {
        let cache = tft_cache::MetadataCache::new(
            vault_resolver(&self.vault),
            self.search_documents
                .iter()
                .map(|document| (document.path.clone(), document.metadata.clone())),
        );
        cache.plan_heading_rename(path, own_text, line, name, &|source| {
            self.vault
                .lookup(source)
                .ok()
                .map(|node| document_text(&self.vault, node))
        })
    }

    pub fn apply_heading_rename(
        &mut self,
        path: &str,
        plan: &tft_cache::HeadingRename,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some((node, active_path)) = self
            .model
            .active()
            .and_then(|group| group.active())
            .and_then(|tab| Some((tab.node?, tab.path.as_deref()?)))
        else {
            return Err("There is no active note to rename a heading in.".into());
        };
        if active_path != path {
            return Err("The active note changed before the heading rename was applied.".into());
        }
        let current_heading = self.active_editor().read(cx).heading_to_rename();
        if !current_heading.is_some_and(|heading| {
            heading.line_start == plan.heading.line_start && heading.span == plan.heading.span
        }) {
            return Err("The heading changed before the rename was applied.".into());
        }

        let own_contents = self.active_editor().update(cx, |editor, cx| {
            editor.apply_heading_rename(plan.own.clone(), &plan.heading, window, cx);
            editor.file_contents()
        });
        self.vault.set_text(node, own_contents.clone());
        let mut changed = vec![(node, path.to_owned(), own_contents)];
        for rewrite in &plan.rewrites {
            let Some(rewritten_node) = self.vault.lookup(&rewrite.old_path).ok() else {
                continue;
            };
            self.vault.set_text(rewritten_node, rewrite.text.clone());
            changed.push((
                rewritten_node,
                rewrite.old_path.clone(),
                rewrite.text.clone(),
            ));
        }
        for (changed_node, changed_path, contents) in &changed {
            self.upsert_search_document(*changed_node, changed_path.clone(), contents.clone());
        }

        let active_group = self.model.active_group;
        let changed_nodes = changed
            .iter()
            .map(|(node, _, _)| *node)
            .collect::<HashSet<_>>();
        let groups = self
            .model
            .groups
            .iter()
            .filter(|group| {
                group.id != active_group
                    && group
                        .active()
                        .and_then(|tab| tab.node)
                        .is_some_and(|node| changed_nodes.contains(&node))
            })
            .map(|group| group.id)
            .collect::<Vec<_>>();
        for group in groups {
            self.sync_group_document(group, cx);
        }
        for (changed_node, contents) in changed
            .into_iter()
            .map(|(node, _, contents)| (node, contents))
        {
            cx.emit(WebWorkspaceEvent::Edited {
                node: changed_node,
                contents,
            });
        }
        self.schedule_graph_rebuild(cx, false);
        self.rerun_search(cx);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
        Ok(())
    }

    pub fn apply_drive_rename(
        &mut self,
        from: &str,
        to: &str,
        rewrites: &[tft_cache::Rewrite],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.apply_drive_path_change(from, to, None, rewrites, cx)
    }

    pub fn apply_drive_move(
        &mut self,
        from: &str,
        to: &str,
        destination: &str,
        rewrites: &[tft_cache::Rewrite],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.apply_drive_path_change(from, to, Some(destination), rewrites, cx)
    }

    pub(super) fn apply_drive_path_change(
        &mut self,
        from: &str,
        to: &str,
        destination: Option<&str>,
        rewrites: &[tft_cache::Rewrite],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let node = self
            .vault
            .lookup(from)
            .map_err(|_| format!("The file is no longer in the Vault: {from}"))?;
        let parent = if let Some(destination) = destination {
            let parent = self.vault.lookup(destination).map_err(|_| {
                format!("The destination folder is no longer in the Vault: {destination}")
            })?;
            if !matches!(
                self.vault.node(parent).map(|node| &node.kind),
                Some(NodeKind::Folder)
            ) {
                return Err(format!("Not a destination folder: {destination}"));
            }
            parent
        } else {
            self.vault
                .node(node)
                .and_then(|node| node.parent)
                .ok_or_else(|| "The Vault root cannot be renamed as a file.".to_owned())?
        };
        let name = to.rsplit('/').next().unwrap_or(to).to_owned();
        self.vault
            .rename(node, parent, name)
            .map_err(|error| format!("Could not update the Vault index: {error:?}"))?;
        for rewrite in rewrites {
            let path = if rewrite.old_path == from {
                to
            } else {
                rewrite.old_path.as_str()
            };
            if let Ok(node) = self.vault.lookup(path) {
                self.vault.set_text(node, rewrite.text.clone());
            }
        }
        let renames = HashMap::from([(from.to_owned(), to.to_owned())]);
        for group in &mut self.model.groups {
            for tab in &mut group.tabs {
                if let Some(path) = tab.path.as_mut() {
                    if let Some(next) = renames.get(path) {
                        *path = next.clone();
                    }
                }
                for entry in &mut tab.history {
                    if let Some(next) = renames.get(&entry.path) {
                        entry.path = next.clone();
                    }
                }
            }
        }
        let rewritten_texts = rewrites
            .iter()
            .map(|rewrite| {
                (
                    if rewrite.old_path == from {
                        to.to_owned()
                    } else {
                        rewrite.old_path.clone()
                    },
                    rewrite.text.clone(),
                )
            })
            .collect::<HashMap<_, _>>();
        for (group_id, views) in &self.group_views {
            let Some(tab) = self.model.group(*group_id).and_then(|group| group.active()) else {
                continue;
            };
            if let Some(path) = tab.path.as_deref() {
                let Some(node) = tab.node else {
                    continue;
                };
                let text = rewritten_texts.get(path).cloned();
                if text.is_none() && path != to {
                    continue;
                }
                views.editor.update(cx, |editor, cx| {
                    if let Some(text) = text {
                        let offset = editor.selection().end;
                        editor.set_workspace_document(to.to_owned(), text, cx);
                        editor.reveal_offset(offset, cx);
                    } else {
                        editor.set_name(path.to_owned());
                    }
                });
                let contents = rewritten_texts
                    .get(path)
                    .cloned()
                    .unwrap_or_else(|| document_text(&self.vault, node));
                let source = VaultEmbedSource::new(&self.vault);
                let model = document_render::build_with(
                    path,
                    &contents,
                    &source,
                    document_render::BuildOptions::default(),
                );
                views.document_view.update(cx, |document_view, cx| {
                    document_view.set_note(Some(path.to_owned()), model, cx);
                });
            }
        }
        let mut tree = FileTree::from_vault_sorted(&self.vault, self.tree.sort());
        tree.preserve_view_from(&self.tree);
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        self.tree.reveal(to);
        self.recent_files = self
            .recent_files
            .iter()
            .map(|path| renames.get(path).cloned().unwrap_or_else(|| path.clone()))
            .collect();
        self.search_documents = build_search_index(&self.vault);
        for rewrite in rewrites {
            if let Ok(node) = self.vault.lookup(if rewrite.old_path == from {
                to
            } else {
                &rewrite.old_path
            }) {
                cx.emit(WebWorkspaceEvent::Edited {
                    node,
                    contents: rewrite.text.clone(),
                });
            }
        }
        self.schedule_graph_rebuild(cx, true);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
        Ok(())
    }

    pub fn insert_drive_note(
        &mut self,
        id: String,
        name: String,
        path: String,
        contents: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<NodeId, String> {
        self.insert_drive_file(
            id,
            name,
            path,
            contents,
            tft_formats::FileKind::Markdown,
            window,
            cx,
        )
    }

    pub fn insert_drive_canvas(
        &mut self,
        id: String,
        name: String,
        path: String,
        contents: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<NodeId, String> {
        self.insert_drive_file(
            id,
            name,
            path,
            contents,
            tft_formats::FileKind::Canvas,
            window,
            cx,
        )
    }

    pub fn insert_drive_graph(
        &mut self,
        id: String,
        name: String,
        path: String,
        contents: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<NodeId, String> {
        self.insert_drive_file(
            id,
            name,
            path,
            contents,
            tft_formats::FileKind::Graph,
            window,
            cx,
        )
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the call carries the view's state at this boundary"
    )]
    pub(super) fn insert_drive_file(
        &mut self,
        id: String,
        name: String,
        path: String,
        contents: String,
        kind: tft_formats::FileKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<NodeId, String> {
        let (parent_path, _) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        self.can_create_note(parent_path, &name)?;
        let parent_id = self
            .drive_folder_id(parent_path)
            .ok_or_else(|| format!("The Drive folder has no identity: {parent_path}"))?;
        let parent = BackendObjectId::Drive(parent_id);
        let node = self.vault.upsert_object(
            BackendObjectId::Drive(id),
            Some(parent),
            name,
            NodeKind::File(FileMeta {
                kind,
                size: contents.len() as u64,
                mtime: 0,
                ctime: 0,
            }),
            None,
        );
        self.vault.rebuild_indexes();
        self.vault.set_text(node, contents);
        self.loaded_texts.insert(node);
        let mut tree = FileTree::from_vault(&self.vault);
        tree.preserve_view_from(&self.tree);
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        let path = self
            .vault
            .path(node)
            .ok_or_else(|| "The new note has no Vault path.".to_string())?
            .to_owned();
        if kind == tft_formats::FileKind::Markdown {
            self.upsert_search_document(node, path.clone(), document_text(&self.vault, node));
        }
        self.refresh_embed_source(cx);
        self.schedule_graph_rebuild(cx, false);
        self.open(node, path, false, window, cx);
        Ok(node)
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "the call carries the view's state at this boundary"
    )]
    pub fn insert_drive_copy(
        &mut self,
        id: String,
        name: String,
        path: String,
        kind: tft_formats::FileKind,
        size: u64,
        mtime: u64,
        ctime: u64,
        contents: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<NodeId, String> {
        let (parent_path, _) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        let parent_id = {
            let parent = self
                .vault
                .lookup(parent_path)
                .map_err(|_| format!("Folder not found: {parent_path}"))?;
            if !matches!(
                self.vault.node(parent).map(|node| &node.kind),
                Some(NodeKind::Folder)
            ) {
                return Err(format!("Not a folder: {parent_path}"));
            }
            let id = self
                .drive_folder_id(parent_path)
                .ok_or_else(|| format!("The Drive folder has no identity: {parent_path}"))?;
            id
        };
        self.can_create_note(parent_path, &name)?;
        let node = self.vault.upsert_object(
            BackendObjectId::Drive(id),
            Some(BackendObjectId::Drive(parent_id)),
            name,
            NodeKind::File(FileMeta {
                kind,
                size,
                mtime,
                ctime,
            }),
            None,
        );
        self.vault.rebuild_indexes();
        if let Some(contents) = contents {
            self.vault.set_text(node, contents.clone());
            self.loaded_texts.insert(node);
            if kind == tft_formats::FileKind::Markdown {
                let path = self.vault.path(node).unwrap_or_default().to_owned();
                self.upsert_search_document(node, path, contents);
                if let Some(document) = self
                    .search_documents
                    .iter_mut()
                    .find(|document| document.node == node)
                {
                    document.mtime = mtime;
                    document.ctime = ctime;
                }
            }
        }
        let mut tree = FileTree::from_vault(&self.vault);
        tree.preserve_view_from(&self.tree);
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        self.refresh_embed_source(cx);
        self.schedule_graph_rebuild(cx, false);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        Ok(node)
    }

    pub fn remove_drive_file(
        &mut self,
        node: NodeId,
        path: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.vault.lookup(path).ok() != Some(node) {
            return Err(format!("The file is no longer in the Vault: {path}"));
        }
        // Deleting a folder also closes every tab under it.
        let removed_prefix = format!("{path}/");
        let removed_path =
            |candidate: &str| candidate == path || candidate.starts_with(&removed_prefix);
        self.store_group_editor_text(self.model.active_group, cx);
        let groups = self
            .model
            .groups
            .iter()
            .map(|group| group.id)
            .collect::<Vec<_>>();
        for group_id in &groups {
            let remove = self
                .model
                .group(*group_id)
                .map(|group| {
                    group
                        .tabs
                        .iter()
                        .enumerate()
                        .filter_map(|(index, tab)| {
                            (tab.node == Some(node)
                                || tab.path.as_deref().is_some_and(removed_path))
                            .then_some(index)
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for index in remove.into_iter().rev() {
                self.model.close(*group_id, index);
            }
            if let Some(group) = self.model.group_mut(*group_id) {
                for tab in &mut group.tabs {
                    let current = tab.history.get(tab.history_ix.saturating_sub(1)).cloned();
                    tab.history.retain(|entry| !removed_path(&entry.path));
                    if let Some(current) = current.filter(|entry| !removed_path(&entry.path)) {
                        tab.history_ix = tab
                            .history
                            .iter()
                            .rposition(|entry| entry.path == current.path)
                            .map_or(0, |index| index + 1);
                    }
                    if tab.history.is_empty() {
                        if let Some(current_path) = tab.path.clone() {
                            let mut entry = tft_app::HistoryEntry::new(current_path, tab.mode);
                            entry.node = tab.node;
                            tab.history.push(entry);
                            tab.history_ix = 1;
                        }
                    }
                }
            }
        }

        let removed = self.vault.remove(node);
        self.search_documents
            .retain(|document| !removed.contains(&document.node));
        self.recent_files
            .retain(|recent| !removed_path(recent.as_str()));
        for removed_node in &removed {
            self.loaded_texts.remove(removed_node);
            self.requested_text.remove(removed_node);
            self.loaded_folders.remove(removed_node);
            self.requested_folders.remove(removed_node);
            self.loading_folders.remove(removed_node);
            self.canvas_scenes.remove(removed_node);
            self.canvas_viewports.remove(removed_node);
            self.canvas_loading.remove(removed_node);
            self.canvas_errors.remove(removed_node);
            self.canvas_saving.remove(removed_node);
            self.media_previews.remove(removed_node);
            self.media_preview_loading.remove(removed_node);
            self.media_preview_errors.remove(removed_node);
            self.pdf_loading.remove(removed_node);
            self.pdf_loaded.remove(removed_node);
            self.pdf_errors.remove(removed_node);
        }
        let mut tree = FileTree::from_vault(&self.vault);
        tree.preserve_view_from(&self.tree);
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        for group_id in &groups {
            self.sync_group_document(*group_id, cx);
        }
        self.refresh_embed_source(cx);
        self.schedule_graph_rebuild(cx, false);
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
        Ok(())
    }

    pub fn insert_drive_folder(
        &mut self,
        id: String,
        name: String,
        path: String,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let (parent_path, _) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        self.can_create_note(parent_path, &name)?;
        let parent_id = self
            .drive_folder_id(parent_path)
            .ok_or_else(|| format!("The Drive folder has no identity: {parent_path}"))?;
        self.vault.upsert_object(
            BackendObjectId::Drive(id),
            Some(BackendObjectId::Drive(parent_id)),
            name,
            NodeKind::Folder,
            None,
        );
        self.vault.rebuild_indexes();
        let mut tree = FileTree::from_vault(&self.vault);
        tree.preserve_view_from(&self.tree);
        tree.reveal(&path);
        self.tree_selection.retain_in(&tree);
        self.tree = tree;
        self.tree_focused_key = self
            .tree
            .visible_index(&path)
            .and_then(|index| self.tree.row(index).map(|row| row.key.clone()));
        self.emit_workspace_state(cx);
        self.publish_test_state();
        cx.notify();
        Ok(())
    }
}
