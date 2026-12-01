use super::*;

pub(super) fn document_text(vault: &VaultData, node: NodeId) -> String {
    vault
        .text(node)
        .map(|text| text.as_ref().clone())
        .unwrap_or_default()
}

pub(super) fn build_search_index(vault: &VaultData) -> Vec<SearchDocument> {
    let mut documents = vault
        .files()
        .iter()
        .filter(|file| file.kind == tft_formats::FileKind::Markdown)
        .filter_map(|file| {
            let node = vault.lookup(&file.path).ok()?;
            let contents = vault.text(node)?.clone();
            let metadata = tft_cache::index_markdown(&contents);
            Some(SearchDocument {
                node,
                path: file.path.clone(),
                contents,
                metadata,
                mtime: file.mtime,
                ctime: file.ctime,
            })
        })
        .collect::<Vec<_>>();
    documents.sort_by(|a, b| tft_search::natural_cmp(&a.path, &b.path));
    documents
}

pub(super) fn sort_web_search_hits(hits: &mut [SearchHit], order: SortOrder) {
    hits.sort_by(|a, b| {
        tft_app::search_results::compare_search_results(
            tft_app::search_results::SearchSortKey {
                name: &a.name,
                path: &a.path,
                modified: a.mtime,
                created: a.ctime,
            },
            tft_app::search_results::SearchSortKey {
                name: &b.name,
                path: &b.path,
                modified: b.mtime,
                created: b.ctime,
            },
            order,
        )
    });
}
