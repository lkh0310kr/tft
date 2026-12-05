//! Fold state shared between the Desktop editor/reader views and the local vault store.

use super::{VaultState, Workspace};
use crate::fold_store::FoldStore;
use gpui::Context;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tft_formats::FileKind;

/// Lazily opened fold records for the currently used local vault.
#[derive(Default)]
pub(super) struct FoldStoreState {
    store: Option<(PathBuf, FoldStore)>,
}

impl FoldStoreState {
    pub(super) fn store(&mut self, root: &Path) -> Option<&mut FoldStore> {
        if self.store.as_ref().is_none_or(|(path, _)| path != root) {
            self.store = Some((root.to_path_buf(), FoldStore::open(root)));
        }
        self.store.as_mut().map(|(_, store)| store)
    }
}

impl Workspace {
    /// Writes the open note's folds to the store: on leaving and on quit; the reading
    /// view's go to the editor first, which knows the extents.
    pub(super) fn save_folds(&mut self, path: &str, cx: &mut Context<Self>) {
        if FileKind::from_path(path) != FileKind::Markdown {
            return;
        }
        if self.active_editor().read(cx).name.as_ref() != path {
            return;
        }
        let Some(record) = self.active_editor().read(cx).fold_record() else {
            return;
        };
        let Some(root) = self.vault_session.state.as_ref().map(|s| s.root.clone()) else {
            return;
        };
        if let Some(store) = self.fold_store.store(&root) {
            store.put(path, record);
        }
    }

    /// Restores a note's folds as it opens.
    pub(super) fn restore_folds(
        &mut self,
        path: &str,
        state: &Arc<VaultState>,
        cx: &mut Context<Self>,
    ) {
        let Some(record) = self
            .fold_store
            .store(&state.root)
            .and_then(|store| store.get(path).cloned())
        else {
            return;
        };
        self.active_editor()
            .update(cx, |e, cx| e.set_fold_record(&record, cx));
    }
}
