//! Filename and path matching shared by file switchers in every host.

use std::cmp::Ordering;
use std::ops::Range;

use crate::search::{fuzzy_match, simple_search};

/// Maximum number of ranked rows shown by the Desktop and Web quick switchers.
pub const QUICK_SWITCHER_MAX_RESULTS: usize = 50;

/// The label shared by file rows in both quick switchers.
pub fn quick_switcher_file_label(path: &str) -> String {
    crate::file_tree::display_name(path.rsplit('/').next().unwrap_or(path)).to_owned()
}

/// Builds the secondary label shown under a file or alias in the quick switcher.
pub fn quick_switcher_detail(path: &str, alias: bool) -> Option<String> {
    if alias {
        Some(format!(
            "alias of {}",
            path.rsplit('/')
                .next()
                .unwrap_or(path)
                .trim_end_matches(".md")
        ))
    } else {
        path.rsplit_once('/').map(|(parent, _)| parent.to_owned())
    }
}

/// One file or alias offered by a host's Quick Switcher. `alias` rows match
/// only their label; file rows may also match a Vault-relative path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSwitcherCandidate {
    pub path: String,
    pub label: String,
    pub alias: bool,
    pub downranked: bool,
}

/// A ranked candidate refers to its input index so each host can retain its
/// own row data while sharing all matching and ordering rules.
pub struct RankedMatch {
    pub candidate_index: usize,
    pub score: f64,
    pub ranges: Vec<Range<usize>>,
}

/// Ranks file switcher entries for a query. Empty queries show recent files
/// in their supplied order and omit excluded files; non-empty queries match
/// file names, aliases and file paths, with excluded files sorted last.
fn rank_candidates(
    candidates: &[QuickSwitcherCandidate],
    recent: &[String],
    query: &str,
) -> Vec<RankedMatch> {
    if query.is_empty() {
        return recent
            .iter()
            .enumerate()
            .filter_map(|(recent_index, path)| {
                candidates
                    .iter()
                    .position(|candidate| {
                        !candidate.alias && !candidate.downranked && candidate.path == path.as_str()
                    })
                    .map(|candidate_index| RankedMatch {
                        candidate_index,
                        score: -(recent_index as f64),
                        ranges: Vec::new(),
                    })
            })
            .collect();
    }

    let mut results = candidates
        .iter()
        .enumerate()
        .filter_map(|(candidate_index, candidate)| {
            let by_label = label_match(query, &candidate.label);
            let by_path = (!candidate.alias)
                .then(|| label_match(query, &candidate.path))
                .flatten()
                .map(|(score, _)| (10_000.0 + 9_000.0 * score / (score + 50_000.0), Vec::new()));
            let best = match (by_label, by_path) {
                (Some((label_score, ranges)), Some((path_score, _)))
                    if label_score >= path_score =>
                {
                    Some((label_score, ranges))
                }
                (_, Some((path_score, ranges))) => Some((path_score, ranges)),
                (Some((label_score, ranges)), None) => Some((label_score, ranges)),
                (None, None) => None,
            }?;
            let score = best.0 - if candidate.alias { 500.0 } else { 0.0 };
            Some((
                candidate_index,
                score,
                best.1,
                &candidate.label,
                &candidate.path,
                candidate.downranked,
            ))
        })
        .collect::<Vec<_>>();
    results.sort_by(|a, b| {
        compare_results(
            ResultKey {
                score: a.1,
                label: a.3,
                path: a.4,
                downranked: a.5,
            },
            ResultKey {
                score: b.1,
                label: b.3,
                path: b.4,
                downranked: b.5,
            },
        )
    });
    results
        .into_iter()
        .map(|(candidate_index, score, ranges, ..)| RankedMatch {
            candidate_index,
            score,
            ranges,
        })
        .collect()
}

/// Compiles a quick-switcher query, ranks its candidates and applies the
/// shared result limit. Hosts retain candidate collection and row payloads.
pub fn quick_switcher_results(
    candidates: &[QuickSwitcherCandidate],
    recent: &[String],
    query: &str,
) -> Vec<RankedMatch> {
    rank_candidates(candidates, recent, query.trim())
        .into_iter()
        .take(QUICK_SWITCHER_MAX_RESULTS)
        .collect()
}

/// Candidate rows for a list of files. Hosts supply only the backend data:
/// path, kind and aliases (frontmatter for Desktop, search metadata for Web).
pub fn candidates(
    files: impl IntoIterator<Item = (String, tft_formats::FileKind, Vec<String>)>,
    show_unsupported: bool,
    switcher: &tft_formats::config::SwitcherConfig,
    is_excluded: impl Fn(&str) -> bool,
) -> Vec<QuickSwitcherCandidate> {
    let mut out = Vec::new();
    for (path, kind, aliases) in files {
        out.extend(file_candidates(
            &path,
            kind,
            aliases,
            show_unsupported,
            switcher,
            is_excluded(&path),
        ));
    }
    out
}

/// One file's quick-switcher rows: the file itself, then one row per alias,
/// in that order. An unoffered kind has no rows. Both hosts build their
/// candidate lists through this so labels, alias markers and downranking
/// cannot drift.
pub fn file_candidates(
    path: &str,
    kind: tft_formats::FileKind,
    aliases: impl IntoIterator<Item = String>,
    show_unsupported: bool,
    switcher: &tft_formats::config::SwitcherConfig,
    downranked: bool,
) -> Vec<QuickSwitcherCandidate> {
    if !offers(kind, show_unsupported, switcher) {
        return Vec::new();
    }
    let mut rows = vec![QuickSwitcherCandidate {
        path: path.to_owned(),
        label: quick_switcher_file_label(path),
        alias: false,
        downranked,
    }];
    rows.extend(aliases.into_iter().map(|label| QuickSwitcherCandidate {
        path: path.to_owned(),
        label,
        alias: true,
        downranked,
    }));
    rows
}

/// Whether a file kind is available to the file switcher under the vault's
/// global unsupported-file setting and the switcher's attachment options.
pub fn offers(
    kind: tft_formats::FileKind,
    show_unsupported: bool,
    switcher: &tft_formats::config::SwitcherConfig,
) -> bool {
    match kind {
        tft_formats::FileKind::Other => {
            show_unsupported && switcher.show_all_file_types.unwrap_or(false)
        }
        tft_formats::FileKind::Image
        | tft_formats::FileKind::Audio
        | tft_formats::FileKind::Video
        | tft_formats::FileKind::Pdf => switcher.show_attachments.unwrap_or(true),
        tft_formats::FileKind::Markdown
        | tft_formats::FileKind::Canvas
        | tft_formats::FileKind::Graph
        | tft_formats::FileKind::RadialTree => true,
    }
}

/// Sort key for filename and alias rows. Excluded files sort last; within
/// either group, stronger matches and shorter labels rank first.
pub struct ResultKey<'a> {
    pub score: f64,
    pub label: &'a str,
    pub path: &'a str,
    pub downranked: bool,
}

pub fn compare_results(a: ResultKey<'_>, b: ResultKey<'_>) -> Ordering {
    a.downranked
        .cmp(&b.downranked)
        .then_with(|| b.score.partial_cmp(&a.score).unwrap_or(Ordering::Equal))
        .then_with(|| a.label.len().cmp(&b.label.len()))
        .then_with(|| a.path.cmp(b.path))
}

/// Scores a multi-token query against a file label. Exact, prefix, word-start
/// and substring matches outrank fuzzy subsequences. Every whitespace token
/// must match independently so separated words do not become one subsequence.
pub fn label_match(query: &str, label: &str) -> Option<(f64, Vec<Range<usize>>)> {
    let mut score = 0.0;
    let mut ranges = Vec::new();
    for token in query.split_whitespace() {
        let (token_score, mut token_ranges) = token_match(token, label)?;
        score += token_score;
        ranges.append(&mut token_ranges);
    }
    ranges.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    Some((score, merged))
}

fn token_match(token: &str, label: &str) -> Option<(f64, Vec<Range<usize>>)> {
    if let Some(ranges) = simple_search(token, label) {
        let range = ranges.first()?;
        if label.eq_ignore_ascii_case(token) {
            return Some((100_000.0, ranges));
        }
        if range.start == 0 {
            return Some((80_000.0 - label.chars().count() as f64, ranges));
        }
        let word_start = label[..range.start]
            .chars()
            .next_back()
            .is_some_and(|previous| !previous.is_alphanumeric());
        if word_start {
            return Some((60_000.0 - range.start as f64, ranges));
        }
        return Some((50_000.0 - range.start as f64, ranges));
    }
    fuzzy_match(token, label).map(|matched| (20_000.0 + matched.score, matched.ranges))
}

#[cfg(test)]
mod quick_switcher_tests {
    use super::*;

    #[test]
    fn file_candidates_keep_the_file_alias_order_and_skip_unoffered_kinds() {
        let switcher = tft_formats::config::SwitcherConfig::default();
        let rows = file_candidates(
            "Folder/Note.md",
            tft_formats::FileKind::Markdown,
            vec!["Alias".to_owned()],
            false,
            &switcher,
            true,
        );
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].label, "Note");
        assert!(!rows[0].alias);
        assert!(rows[0].downranked);
        assert_eq!(rows[1].label, "Alias");
        assert!(rows[1].alias);
        assert_eq!(rows[1].path, "Folder/Note.md");

        assert!(file_candidates(
            "Folder/data.bin",
            tft_formats::FileKind::Other,
            Vec::new(),
            false,
            &switcher,
            false,
        )
        .is_empty());
    }

    #[test]
    fn candidate_collection_keeps_file_and_alias_order() {
        let switcher = tft_formats::config::SwitcherConfig::default();
        let rows = candidates(
            [
                (
                    "A.md".to_owned(),
                    tft_formats::FileKind::Markdown,
                    vec!["Alpha".to_owned()],
                ),
                (
                    "B.md".to_owned(),
                    tft_formats::FileKind::Markdown,
                    Vec::new(),
                ),
            ],
            false,
            &switcher,
            |path| path == "B.md",
        );
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].label, "A");
        assert_eq!(rows[1].label, "Alpha");
        assert_eq!(rows[2].path, "B.md");
        assert!(rows[2].downranked);
    }

    #[test]
    fn quick_switcher_results_trim_queries_and_apply_the_shared_limit() {
        let candidates = (0..60)
            .map(|index| QuickSwitcherCandidate {
                path: format!("Notes/Note {index:02}.md"),
                label: format!("Note {index:02}"),
                alias: false,
                downranked: false,
            })
            .collect::<Vec<_>>();

        let plain = quick_switcher_results(&candidates, &[], "Note 00");
        let padded = quick_switcher_results(&candidates, &[], "  Note 00  ");
        assert_eq!(
            plain.first().map(|matched| matched.candidate_index),
            padded.first().map(|matched| matched.candidate_index)
        );
        assert_eq!(
            plain.first().map(|matched| &matched.ranges),
            padded.first().map(|m| &m.ranges)
        );

        let all = quick_switcher_results(&candidates, &[], "Note");
        assert_eq!(all.len(), QUICK_SWITCHER_MAX_RESULTS);
    }

    #[test]
    fn quick_switcher_labels_and_details_share_filename_rules() {
        assert_eq!(quick_switcher_file_label("Folder/Note.md"), "Note");
        assert_eq!(quick_switcher_file_label("Folder/Image.png"), "Image.png");
        assert_eq!(
            quick_switcher_detail("Folder/Note.md", true).as_deref(),
            Some("alias of Note")
        );
        assert_eq!(
            quick_switcher_detail("Folder/Note.md", false).as_deref(),
            Some("Folder")
        );
    }
}
