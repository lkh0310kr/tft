//! The read-only vault data a graph build needs.

use std::sync::RwLockReadGuard;
use tft_app::VaultData;
use tft_cache::MetadataCache;
use tft_search::ExcludeFilters;

pub trait GraphSource: Send + Sync {
    fn data(&self) -> RwLockReadGuard<'_, VaultData>;
    fn cache(&self) -> RwLockReadGuard<'_, MetadataCache>;
    fn excluded(&self) -> RwLockReadGuard<'_, ExcludeFilters>;
}

use tft_app::vault_state::VaultState;

impl GraphSource for VaultState {
    fn data(&self) -> RwLockReadGuard<'_, VaultData> {
        self.data()
    }

    fn cache(&self) -> RwLockReadGuard<'_, MetadataCache> {
        self.cache()
    }

    fn excluded(&self) -> RwLockReadGuard<'_, ExcludeFilters> {
        self.excluded()
    }
}
