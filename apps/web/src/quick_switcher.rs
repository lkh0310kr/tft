use super::*;

impl tft_app::quick_switcher::QuickSwitcherHost for WebWorkspace {
    fn quick_switcher(&self) -> &Entity<tft_app::quick_switcher::QuickSwitcher> {
        &self.switcher
    }

    fn quick_switcher_state(
        &mut self,
    ) -> &mut tft_app::quick_switcher::QuickSwitcherState {
        &mut self.quick_switcher
    }

    fn quick_switcher_recent(&self) -> Vec<String> {
        self.recent_files.clone()
    }

    fn quick_switcher_candidates(
        &self,
    ) -> Vec<tft_app::file_switcher::QuickSwitcherCandidate> {
        self.quick_switcher_candidates()
    }

    fn open_quick_switcher_path(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(node) = self.vault.lookup(&path) {
            self.open(node, path, false, window, cx);
        }
    }

    fn focus_after_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_editor(window, cx);
    }
}

impl WebWorkspace {
    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        tft_app::quick_switcher::open(self, "", window, cx);
        cx.notify();
    }


    /// The candidates the shared switcher ranks. Web's Vault is lazy, so this
    /// is rebuilt whenever the switcher opens rather than kept across edits.
    pub(super) fn quick_switcher_candidates(
        &self,
    ) -> Vec<tft_app::file_switcher::QuickSwitcherCandidate> {
        let documents = self
            .search_documents
            .iter()
            .map(|document| (document.node, document))
            .collect::<HashMap<_, _>>();
        let files = self.vault.file_ids().into_iter().map(|(node, file)| {
            let aliases = documents
                .get(&node)
                .map(|document| tft_cache::frontmatter_aliases(&document.metadata))
                .unwrap_or_default();
            (file.path, file.kind, aliases)
        });
        tft_app::file_switcher::candidates(
            files,
            tft_formats::defaults::SHOW_UNSUPPORTED_FILES,
            &self.switcher_config,
            |path| self.excluded.is_excluded(path),
        )
    }
}
