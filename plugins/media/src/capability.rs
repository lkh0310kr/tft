//! File access service required by media previews.

use std::path::PathBuf;

pub trait MediaCapability: Send + Sync {
    fn absolute_path(&self, path: &str) -> PathBuf;
}
