use crate::vault_state::VaultState;
use std::sync::Arc;
use tft_suggest::{self as suggest, Accept, Item, Suggestion, Triggered, Vault};
use tft_suggest::{SuggestionInsertion, SuggestionSource};

/// Adapts the Desktop's live vault/index to the shared editor contract.
pub struct DesktopSuggestionSource {
    state: Arc<VaultState>,
}

impl DesktopSuggestionSource {
    pub fn new(state: Arc<VaultState>) -> Self {
        Self { state }
    }

    fn with_vault<R>(&self, source: &str, f: impl FnOnce(&Vault<'_>) -> R) -> R {
        let vault = self.state.vault();
        let cache = self.state.cache();
        f(&Vault {
            files: vault.files(),
            cache: &cache,
            source,
            show_unsupported: crate::fixed::SHOW_UNSUPPORTED_FILES,
            excluded: &self.state.excluded(),
        })
    }
}

impl SuggestionSource for DesktopSuggestionSource {
    fn suggestions(&self, trigger: &Triggered<'_>, source: &str) -> Vec<Suggestion> {
        self.with_vault(source, |vault| suggest::suggestions(trigger, vault))
    }

    fn insert(
        &self,
        trigger: &Triggered<'_>,
        item: &Item,
        accept: Accept,
        source: &str,
        options: suggest::Options,
    ) -> Result<SuggestionInsertion, String> {
        let text = self.with_vault(source, |vault| {
            suggest::insert(trigger, item, accept, vault, &options)
        });
        Ok(SuggestionInsertion { text })
    }
}
