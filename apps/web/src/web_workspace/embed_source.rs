use super::*;
use std::sync::Mutex;

pub(super) struct VaultEmbedSource<'a> {
    vault: &'a VaultData,
    resolver: LinkResolver,
}

impl<'a> VaultEmbedSource<'a> {
    pub(super) fn new(vault: &'a VaultData) -> Self {
        Self {
            vault,
            resolver: vault_resolver(vault),
        }
    }
}

impl EmbedSource for VaultEmbedSource<'_> {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String> {
        self.resolver
            .resolve(linktext, source_path)
            .map(str::to_owned)
    }

    fn read(&self, path: &str) -> Option<String> {
        let node = self.vault.lookup(path).ok()?;
        self.vault.text(node).map(|text| text.as_ref().clone())
    }

    fn absolute(&self, path: &str) -> PathBuf {
        PathBuf::from(path)
    }
}

/// An owned Live Preview embed source over a Vault snapshot. Editors build
/// widgets (tables, Mermaid, embeds) on a background thread and cannot borrow
/// `WebWorkspace`'s vault, so the host refreshes this snapshot when the vault
/// gains files or text.
pub(super) struct WebEmbedSource {
    snapshot: Mutex<WebEmbedSnapshot>,
}

struct WebEmbedSnapshot {
    resolver: LinkResolver,
    texts: HashMap<String, Arc<String>>,
}

impl WebEmbedSource {
    pub(super) fn new(vault: &VaultData) -> Self {
        Self {
            snapshot: Mutex::new(WebEmbedSnapshot::from_vault(vault)),
        }
    }

    pub(super) fn refresh(&self, vault: &VaultData) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = WebEmbedSnapshot::from_vault(vault);
        }
    }
}

impl WebEmbedSnapshot {
    fn from_vault(vault: &VaultData) -> Self {
        Self {
            resolver: vault_resolver(vault),
            texts: vault
                .file_ids()
                .into_iter()
                .filter_map(|(node, file)| vault.text(node).map(|text| (file.path, text.clone())))
                .collect(),
        }
    }
}

impl EmbedSource for WebEmbedSource {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String> {
        let snapshot = self.snapshot.lock().ok()?;
        snapshot
            .resolver
            .resolve(linktext, source_path)
            .map(str::to_owned)
    }

    fn read(&self, path: &str) -> Option<String> {
        let snapshot = self.snapshot.lock().ok()?;
        snapshot.texts.get(path).map(|text| text.as_ref().clone())
    }

    fn absolute(&self, path: &str) -> PathBuf {
        PathBuf::from(path)
    }
}
