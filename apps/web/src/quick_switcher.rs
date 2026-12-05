use super::*;

impl WebWorkspace {
    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_switcher_open = true;
        let candidates = self.quick_switcher_candidates();
        let recent = self.recent_files.clone();
        self.switcher.update(cx, |switcher, cx| {
            switcher.set_candidates(candidates, cx);
            switcher.open(recent, "", window, cx);
        });
        cx.notify();
    }

    /// The candidates the shared switcher ranks. Web's Vault is lazy, so this
    /// is rebuilt whenever the switcher opens rather than kept across edits.
    pub(super) fn quick_switcher_candidates(
        &self,
    ) -> Vec<tft_app::file_switcher::QuickSwitcherCandidate> {
        let mut candidates = Vec::new();
        let documents = self
            .search_documents
            .iter()
            .map(|document| (document.node, document))
            .collect::<HashMap<_, _>>();
        for (node, file) in self.vault.file_ids() {
            let aliases = documents
                .get(&node)
                .map(|document| tft_cache::frontmatter_aliases(&document.metadata))
                .unwrap_or_default();
            candidates.extend(tft_app::file_switcher::file_candidates(
                &file.path,
                file.kind,
                aliases,
                tft_formats::defaults::SHOW_UNSUPPORTED_FILES,
                &self.switcher_config,
                self.excluded.is_excluded(&file.path),
            ));
        }
        candidates
    }
}
