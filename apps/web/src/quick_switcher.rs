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
            if !tft_app::file_switcher::offers(
                file.kind,
                tft_formats::defaults::SHOW_UNSUPPORTED_FILES,
                &self.switcher_config,
            ) {
                continue;
            }
            let downranked = self.excluded.is_excluded(&file.path);
            let label = tft_app::file_switcher::quick_switcher_file_label(&file.path);
            candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                path: file.path.clone(),
                label,
                alias: false,
                downranked,
            });
            if let Some(document) = documents.get(&node) {
                for alias in tft_cache::frontmatter_aliases(&document.metadata) {
                    candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                        path: file.path.clone(),
                        label: alias,
                        alias: true,
                        downranked,
                    });
                }
            }
        }
        candidates
    }
}
