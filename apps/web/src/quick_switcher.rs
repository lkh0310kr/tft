use super::*;

impl WebWorkspace {
    pub(super) fn open_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_switcher_open = true;
        self.quick_switcher_selected = 0;
        self.quick_switcher_input
            .update(cx, |input, cx| input.set_text("", cx));
        let focus = self.quick_switcher_input.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    pub(super) fn quick_switcher_results(&self, cx: &App) -> Vec<QuickSwitcherHit> {
        let query = self.quick_switcher_input.read(cx).text().to_owned();
        let mut candidate_nodes = Vec::new();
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
            let name = tft_app::file_switcher::quick_switcher_file_label(&file.path);
            candidate_nodes.push(node);
            candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                path: file.path.clone(),
                label: name,
                alias: false,
                downranked,
            });
            if !query.trim().is_empty() {
                if let Some(document) = documents.get(&node) {
                    for alias in tft_cache::frontmatter_aliases(&document.metadata) {
                        candidate_nodes.push(node);
                        candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                            path: file.path.clone(),
                            label: alias,
                            alias: true,
                            downranked,
                        });
                    }
                }
            }
        }
        tft_app::file_switcher::quick_switcher_results(&candidates, &self.recent_files, &query)
            .into_iter()
            .map(|ranked| {
                let candidate = &candidates[ranked.candidate_index];
                QuickSwitcherHit {
                    node: candidate_nodes[ranked.candidate_index],
                    path: candidate.path.clone(),
                    label: candidate.label.clone(),
                    alias: candidate.alias,
                    ranges: ranked.ranges,
                    downranked: candidate.downranked,
                }
            })
            .collect()
    }

    pub(super) fn open_quick_switcher_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(hit) = self
            .quick_switcher_results(cx)
            .get(self.quick_switcher_selected)
            .cloned()
        {
            self.pending_quick_switcher_open = Some((hit.node, hit.path));
            self.quick_switcher_open = false;
            cx.notify();
        }
    }
}
