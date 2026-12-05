//! Host services required by the Graph pane.

use tft_plugin_api::tft_cache::MetadataCache;
use tft_plugin_api::tft_domain::VaultData;
use tft_plugin_api::tft_search::ExcludeFilters;
use tft_plugin_api::tft_vault::WriteStatus;

#[derive(Clone)]
pub struct GraphSnapshot {
    pub data: VaultData,
    pub cache: MetadataCache,
    pub excluded: ExcludeFilters,
}

pub trait GraphCapability: Send + Sync {
    fn snapshot(&self) -> GraphSnapshot;
    fn read_text(&self, path: &str) -> Option<String>;
    fn write_if_unchanged_by(
        &self,
        path: &str,
        unchanged: &dyn Fn(&str) -> bool,
        bytes: &[u8],
    ) -> Result<WriteStatus, String>;
}
