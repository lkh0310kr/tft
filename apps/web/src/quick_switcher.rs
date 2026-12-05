use super::*;

impl WebWorkspace {
    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let candidates = self.quick_switcher_candidates();
        let recent = self.recent_files.clone();
        tft_app::quick_switcher::open(
            &self.switcher,
            &mut self.state.switcher,
            candidates,
            recent,
            "",
            window,
            cx,
        );
        cx.notify();
    }

    #[allow(dead_code)] // called by impl_quick_switcher_effects!
    pub(super) fn quick_switcher_open_path(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Ok(node) = self.vault.lookup(&path) {
            self.open(node, path, false, window, cx);
        }
    }

    #[allow(dead_code)] // called by impl_quick_switcher_effects!
    pub(super) fn quick_switcher_focus_after_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_editor(window, cx);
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

tft_app::impl_quick_switcher_effects!(WebWorkspace);
