//! Host services and immutable index data required by the Search pane.

use tft_plugin_api::tft_cache::CachedMetadata;
use tft_plugin_api::tft_search::ExcludeFilters;

#[derive(Clone)]
pub struct SearchDocument {
    pub path: String,
    pub metadata: CachedMetadata,
    pub text: String,
    pub mtime: u64,
    pub ctime: u64,
}

#[derive(Clone)]
pub struct SearchSnapshot {
    pub documents: Vec<SearchDocument>,
    pub excluded: ExcludeFilters,
}

pub trait SearchCapability: Send + Sync {
    fn snapshot(&self) -> SearchSnapshot;
    fn read_text(&self, path: &str) -> Option<String>;
}
