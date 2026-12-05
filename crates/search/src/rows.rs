//! Flattened search rows: one per file and one per visible match.

use crate::{FileResult, SearchFolds};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRow {
    File { ix: usize },
    Match { ix: usize, m: usize },
}

impl SearchRow {
    pub fn file(self) -> usize {
        match self {
            SearchRow::File { ix } | SearchRow::Match { ix, .. } => ix,
        }
    }

    pub fn matched_line(self) -> Option<usize> {
        match self {
            SearchRow::File { .. } => None,
            SearchRow::Match { m, .. } => Some(m),
        }
    }
}

/// The rows a result list draws: each file, then its matches while open.
pub fn search_rows<'a>(
    results: impl IntoIterator<Item = &'a FileResult>,
    folds: &SearchFolds,
) -> Vec<SearchRow> {
    let mut rows = Vec::new();
    for (ix, file) in results.into_iter().enumerate() {
        rows.push(SearchRow::File { ix });
        if !folds.is_collapsed(&file.path) {
            rows.extend((0..file.matches.len()).map(|m| SearchRow::Match { ix, m }));
        }
    }
    rows
}
