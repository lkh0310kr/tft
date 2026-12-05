//! Shared per-file search results and their ordering for Desktop and Web
//! search views.

use std::cmp::Ordering;
use std::ops::Range;
use tft_workspace::SortOrder;

use crate::matcher::{Search, SearchFile};
use crate::snippet::{match_lines, MatchLine};

/// One file's search result: the name hit ranges and the matching lines.
#[derive(Debug, Clone)]
pub struct FileResult {
    pub path: String,
    pub name: String,
    /// Hit ranges inside `name`, when the query matched the file name.
    pub name_ranges: Vec<Range<usize>>,
    pub matches: Vec<MatchLine>,
    /// The file's times, for the time orders.
    pub mtime: u64,
    pub ctime: u64,
}

impl FileResult {
    /// What this file contributes to the result count: one per match line,
    /// plus one for a name hit, which Obsidian counts but leaves out of the
    /// number beside the file name.
    pub fn results(&self) -> usize {
        self.matches.len() + usize::from(!self.name_ranges.is_empty())
    }
}

/// Runs `search` against one file and builds its result, the step both
/// hosts repeat for every indexed note.
pub fn file_result(
    search: &Search,
    path: &str,
    content: &str,
    tags: &[String],
    frontmatter: Option<&serde_yaml::Value>,
    mtime: u64,
    ctime: u64,
) -> Option<FileResult> {
    let file = SearchFile {
        path,
        content,
        tags,
        frontmatter,
    };
    let hits = file_matches(search, &file)?;
    Some(FileResult {
        path: path.to_owned(),
        name: hits.name,
        name_ranges: hits.name_ranges,
        matches: hits.lines,
        mtime,
        ctime,
    })
}

/// The order two file results take under `order`.
pub fn compare_file_results(a: &FileResult, b: &FileResult, order: SortOrder) -> Ordering {
    compare_search_results(
        SearchSortKey {
            name: &a.name,
            path: &a.path,
            modified: a.mtime,
            created: a.ctime,
        },
        SearchSortKey {
            name: &b.name,
            path: &b.path,
            modified: b.mtime,
            created: b.ctime,
        },
        order,
    )
}

/// Sorts a result list in place under `order`, as both search views do.
pub fn sort_file_results(results: &mut [FileResult], order: SortOrder) {
    results.sort_by(|a, b| compare_file_results(a, b, order));
}

/// Everything one file contributes to the result list: its display name,
/// the name highlights, and one line per content match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileMatches {
    /// The base name without its `.md` extension.
    pub name: String,
    /// Highlight ranges into `name`.
    pub name_ranges: Vec<Range<usize>>,
    /// The context lines, one per matching content line.
    pub lines: Vec<MatchLine>,
}

impl FileMatches {
    /// The number of result rows this file adds: one per match line, plus
    /// one for a name hit.
    pub fn count(&self) -> usize {
        self.lines.len() + usize::from(!self.name_ranges.is_empty())
    }
}

/// Matches `search` against `file` and derives its result row, or `None`
/// when the file does not match.
pub fn file_matches(search: &Search, file: &SearchFile<'_>) -> Option<FileMatches> {
    let hits = search.matches(file)?;
    let name = file.display_name().to_owned();
    Some(FileMatches {
        name_ranges: clamp_name_ranges(&hits.name, name.len()),
        name,
        lines: match_lines(file.content, &hits.content),
    })
}

/// Name hits are ranged against the base name with its extension; the row
/// shows the name without it, so a hit reaching into `.md` is cut there and
/// one that lies entirely inside it is dropped.
fn clamp_name_ranges(ranges: &[Range<usize>], len: usize) -> Vec<Range<usize>> {
    ranges
        .iter()
        .filter(|range| range.start < len)
        .map(|range| range.start..range.end.min(len))
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct SearchSortKey<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub modified: u64,
    pub created: u64,
}

/// Matches the native Search ordering: natural basename order with a
/// descending full-path tie break, and stable time ordering without a
/// secondary key.
pub fn compare_search_results(
    a: SearchSortKey<'_>,
    b: SearchSortKey<'_>,
    order: SortOrder,
) -> Ordering {
    match order {
        SortOrder::Alphabetical => {
            tft_collation::natural_cmp(a.name, b.name).then_with(|| b.path.cmp(a.path))
        }
        SortOrder::AlphabeticalReverse => {
            tft_collation::natural_cmp(b.name, a.name).then_with(|| b.path.cmp(a.path))
        }
        SortOrder::ByModifiedTime => b.modified.cmp(&a.modified),
        SortOrder::ByModifiedTimeReverse => a.modified.cmp(&b.modified),
        SortOrder::ByCreatedTime => b.created.cmp(&a.created),
        SortOrder::ByCreatedTimeReverse => a.created.cmp(&b.created),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(query: &str, path: &str, content: &str) -> Option<FileMatches> {
        let search = Search::new(query).unwrap();
        let file = SearchFile {
            path,
            content,
            tags: &[],
            frontmatter: None,
        };
        file_matches(&search, &file)
    }

    #[test]
    fn a_name_hit_is_ranged_against_the_display_name() {
        let found = matches("needle", "Notes/Needle.md", "").unwrap();
        assert_eq!(found.name, "Needle");
        assert_eq!(found.name_ranges, vec![0..6]);
        assert!(found.lines.is_empty());
        assert_eq!(found.count(), 1);
    }

    #[test]
    fn a_name_hit_over_the_extension_is_cut() {
        // "le.m" lands at 4..8 in "Needle.md"; the row shows 6 bytes.
        let found = matches("le.m", "Notes/Needle.md", "").unwrap();
        assert_eq!(found.name_ranges, vec![4..6]);
        assert_eq!(found.count(), 1);
    }

    #[test]
    fn a_name_hit_inside_the_extension_is_dropped() {
        let found = matches(".md", "Notes/Needle.md", "").unwrap();
        assert!(found.name_ranges.is_empty());
        assert!(found.lines.is_empty());
        assert_eq!(found.count(), 0);
    }

    #[test]
    fn content_hits_become_one_line_each() {
        let found = matches(
            "needle",
            "Notes/Plain.md",
            "The needle here.\nAnother needle.",
        )
        .unwrap();
        assert_eq!(found.name, "Plain");
        assert!(found.name_ranges.is_empty());
        assert_eq!(found.lines.len(), 2);
        assert_eq!(found.count(), 2);
    }

    #[test]
    fn a_name_and_content_hit_count_separately() {
        let found = matches("needle", "needle.md", "a needle").unwrap();
        assert_eq!(found.name_ranges, vec![0..6]);
        assert_eq!(found.lines.len(), 1);
        assert_eq!(found.count(), 2);
    }

    #[test]
    fn a_file_that_does_not_match_has_no_result() {
        assert!(matches("zebra", "Notes/Needle.md", "a needle").is_none());
    }
}
