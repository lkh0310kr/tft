//! File access and link formatting services required by PDF panes.

use std::path::PathBuf;

pub trait PdfCapability: Send + Sync {
    fn absolute_path(&self, path: &str) -> PathBuf;
    fn link_for_path(&self, source_path: &str, target_path: &str) -> String;
}
