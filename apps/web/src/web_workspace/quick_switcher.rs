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
        let query = self.quick_switcher_input.read(cx).text().trim().to_owned();
        let mut rows = Vec::new();
        let documents = self
            .search_documents
            .iter()
            .map(|document| (document.node, document))
            .collect::<HashMap<_, _>>();
        for (node, file) in self.vault.file_ids() {
            if !tft_app::file_switcher::offers(
                file.kind,
                tft_app::fixed::SHOW_UNSUPPORTED_FILES,
                &self.switcher_config,
            ) {
                continue;
            }
            let downranked = self.excluded.is_excluded(&file.path);
            let name = tft_app::file_tree::display_name(
                file.path.rsplit('/').next().unwrap_or(&file.path),
            )
            .to_owned();
            rows.push((node, file.path.clone(), name, false, downranked));
            if !query.is_empty() {
                if let Some(document) = documents.get(&node) {
                    for alias in tft_cache::frontmatter_aliases(&document.metadata) {
                        rows.push((node, file.path.clone(), alias, true, downranked));
                    }
                }
            }
        }
        let candidates = rows
            .iter()
            .map(
                |(_, path, label, alias, downranked)| tft_app::file_switcher::SwitchCandidate {
                    path,
                    label,
                    alias: *alias,
                    downranked: *downranked,
                },
            )
            .collect::<Vec<_>>();
        tft_app::file_switcher::rank_candidates(&candidates, &self.recent_files, &query)
            .into_iter()
            .take(50)
            .map(|ranked| {
                let (node, path, label, alias, downranked) = &rows[ranked.candidate_index];
                QuickSwitcherHit {
                    node: *node,
                    path: path.clone(),
                    label: label.clone(),
                    alias: *alias,
                    ranges: ranked.ranges,
                    downranked: *downranked,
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
