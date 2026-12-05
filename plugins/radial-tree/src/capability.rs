//! The host snapshot needed to build the radial tree.

use tft_plugin_api::tft_formats::files::VaultFile;

#[derive(Clone)]
pub struct RadialTreeSnapshot {
    pub name: String,
    pub folders: Vec<String>,
    pub files: Vec<VaultFile>,
}

pub trait RadialTreeCapability: Send + Sync {
    fn snapshot(&self) -> RadialTreeSnapshot;
}
