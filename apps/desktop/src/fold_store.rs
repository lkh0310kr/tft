//! Desktop persistence for document fold records.

use crate::fold::Record;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Fold records for one vault, stored in TFT's configuration folder.
#[derive(Debug, Clone, Default)]
pub(crate) struct FoldStore {
    path: Option<PathBuf>,
    notes: BTreeMap<String, Record>,
}

impl FoldStore {
    /// Opens the local store for `root`; without a configuration directory,
    /// records remain available for this session only.
    pub(crate) fn open(root: &Path) -> Self {
        let path = tft_vault::registry::config_dir().map(|dir| {
            dir.join("note-fold")
                .join(format!("{}.json", vault_id(root)))
        });
        let notes = path
            .as_ref()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, notes }
    }

    pub(crate) fn get(&self, path: &str) -> Option<&Record> {
        self.notes.get(path)
    }

    /// Saves a record, or removes it when the note has no folds.
    pub(crate) fn put(&mut self, path: &str, record: Record) {
        let changed = if record.folds.is_empty() {
            self.notes.remove(path).is_some()
        } else if self.notes.get(path) != Some(&record) {
            self.notes.insert(path.to_string(), record);
            true
        } else {
            false
        };
        if changed {
            self.write();
        }
    }

    /// Carries a note's record across a rename or move.
    pub(crate) fn rename(&mut self, from: &str, to: &str) {
        if let Some(record) = self.notes.remove(from) {
            self.notes.insert(to.to_string(), record);
            self.write();
        }
    }

    fn write(&self) {
        let Some(path) = &self.path else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.notes) {
            let _ = std::fs::write(path, text);
        }
    }
}

/// Sixteen hex digits for a vault folder, matching the registry's id shape.
pub(crate) fn vault_id(root: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    root.hash(&mut h);
    format!("{:016x}", h.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fold::FoldRange;

    struct RestoreConfig(Option<std::ffi::OsString>);

    impl Drop for RestoreConfig {
        fn drop(&mut self) {
            if let Some(path) = &self.0 {
                std::env::set_var("TFT_CONFIG_DIR", path);
            } else {
                std::env::remove_var("TFT_CONFIG_DIR");
            }
        }
    }

    #[test]
    fn fold_records_round_trip_outside_the_vault() {
        let dir = tempfile::tempdir().expect("a temp dir");
        let _restore = RestoreConfig(std::env::var_os("TFT_CONFIG_DIR"));
        std::env::set_var("TFT_CONFIG_DIR", dir.path());
        let root = dir.path().join("vault");
        let mut store = FoldStore::open(&root);
        store.put(
            "Sub Folder/Fold Probe.md",
            Record {
                folds: vec![FoldRange { from: 19, to: 26 }],
                lines: 33,
            },
        );
        let again = FoldStore::open(&root);
        assert_eq!(
            again
                .get("Sub Folder/Fold Probe.md")
                .map(|r| r.folds[0].from),
            Some(19)
        );
        let files: Vec<PathBuf> = std::fs::read_dir(dir.path().join("note-fold"))
            .expect("the folder")
            .map(|e| e.expect("an entry").path())
            .collect();
        assert_eq!(files.len(), 1);
        assert!(!root.exists());
    }
}
