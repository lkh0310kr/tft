//! Excluded files: the `userIgnoreFilters` list of `app.json`, as
//! Obsidian 1.15.1's `metadataCache.isUserIgnored` reads it (observed
//! 2026-11-16).
//!
//! Each entry is trimmed first. One that then starts and ends with `/` and
//! has something between is a regular expression, searched for anywhere in
//! the vault path; anything else is a path prefix. Both compare without
//! case: `archive/` excludes `Archive/Old.md`, `/^Archive/` excludes
//! `archive lower/x.md`. A prefix is plain text, so `Archive` excludes
//! `Archived note.md` as well, `*.png` is a literal star, and `/Archive`
//! (no closing slash) is the prefix `/Archive`, which no vault path has. An
//! empty entry, `/`-wrapped nothing (`//`), and a regex that will not
//! compile exclude nothing; the other entries still apply. No flags are
//! read: `/arch/i` is a prefix too.
//!
//! The patterns are JavaScript's in Obsidian and the `regex` crate's here.
//! The two agree on everything a path filter is likely to say; lookaround
//! and backreferences, which the crate does not have, count as a regex that
//! will not compile.

use regex::{Regex, RegexBuilder};

/// A compiled `userIgnoreFilters` list.
#[derive(Debug, Clone, Default)]
pub struct ExcludeFilters {
    rules: Vec<Regex>,
}

impl ExcludeFilters {
    /// Compiles the list as it stands in `app.json`.
    pub fn new<S: AsRef<str>>(filters: &[S]) -> ExcludeFilters {
        ExcludeFilters {
            rules: filters.iter().filter_map(|f| compile(f.as_ref())).collect(),
        }
    }

    /// Whether nothing is excluded, which lets a caller skip the check.
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Whether a vault path (a file or a folder, `/`-separated, no leading
    /// slash) is excluded.
    pub fn is_excluded(&self, path: &str) -> bool {
        self.rules.iter().any(|r| r.is_match(path))
    }
}

/// One entry's pattern: `None` for the entries that exclude nothing.
fn compile(filter: &str) -> Option<Regex> {
    let filter = filter.trim();
    if filter.is_empty() {
        return None;
    }
    let pattern = match filter
        .strip_prefix('/')
        .and_then(|rest| rest.strip_suffix('/'))
    {
        // `//` is a prefix in Obsidian (its pattern is `^\/\/`), not an
        // empty regex that would match every path.
        Some(body) if !body.is_empty() => body.to_string(),
        _ => format!("^{}", regex::escape(filter)),
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(true)
        .build()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The paths of the probe's matcher step.
    const PATHS: &[&str] = &[
        "Archive/Old.md",
        "Archive/Deep/Deepest.md",
        "Archive",
        "Archive.md",
        "Archived note.md",
        "archive lower/lower.md",
        "archive/x.md",
        "Other/Archive/Nested.md",
        "Keep.md",
        "Old twin.md",
        "Archive/pic.png",
        "Data/Table.base",
        "a.png",
        "Notes/Sub/x.md",
        "Notes/Subway.md",
        "Notes/sub/x.md",
        "x.md",
        "Archive Old.md",
        "Drafts/2024/a.md",
        "Folder.with.dots/a.md",
        "Daily/2024-01-01.md",
        "Daily/notes.md",
        ".hidden/a.md",
    ];

    fn excluded(filters: &[&str]) -> Vec<&'static str> {
        let f = ExcludeFilters::new(filters);
        PATHS.iter().copied().filter(|p| f.is_excluded(p)).collect()
    }

    /// Every row of the 2026-11-16 observation step s01: the
    /// filter list and the paths Obsidian 1.15.1 called ignored.
    #[test]
    fn matches_references_table() {
        let all_archive = [
            "Archive/Old.md",
            "Archive/Deep/Deepest.md",
            "Archive",
            "Archive.md",
            "Archived note.md",
            "archive lower/lower.md",
            "archive/x.md",
            "Archive/pic.png",
            "Archive Old.md",
        ];
        let folder = [
            "Archive/Old.md",
            "Archive/Deep/Deepest.md",
            "archive/x.md",
            "Archive/pic.png",
        ];
        let anywhere = [
            "Archive/Old.md",
            "Archive/Deep/Deepest.md",
            "Archive",
            "Archive.md",
            "Archived note.md",
            "archive lower/lower.md",
            "archive/x.md",
            "Other/Archive/Nested.md",
            "Archive/pic.png",
            "Archive Old.md",
        ];
        let rows: &[(&[&str], &[&str])] = &[
            (&[], &[]),
            (&["Archive/"], &folder),
            (&["Archive"], &all_archive),
            (&["/Archive"], &[]),
            (&["archive/"], &folder),
            (&["Archive/Old.md"], &["Archive/Old.md"]),
            (&["Archive/Old"], &["Archive/Old.md"]),
            (&["/arch/"], &anywhere),
            (&["/Arch/"], &anywhere),
            (&["/arch/i"], &[]),
            (&["/^Archive/"], &all_archive),
            (&["/Old\\.md$/"], &["Archive/Old.md", "Archive Old.md"]),
            (&["/[/"], &[]),
            (&["*.png"], &[]),
            (&["/\\.png$/"], &["Archive/pic.png", "a.png"]),
            (
                &["Notes/Sub"],
                &["Notes/Sub/x.md", "Notes/Subway.md", "Notes/sub/x.md"],
            ),
            (&["Notes/Sub/"], &["Notes/Sub/x.md", "Notes/sub/x.md"]),
            (&[" Archive/"], &folder),
            (&[""], &[]),
            (&["/"], &[]),
            (&["/Daily\\/\\d{4}/"], &["Daily/2024-01-01.md"]),
            (
                &["Archive/", "Keep.md"],
                &[
                    "Archive/Old.md",
                    "Archive/Deep/Deepest.md",
                    "archive/x.md",
                    "Keep.md",
                    "Archive/pic.png",
                ],
            ),
            (&["Folder.with.dots"], &["Folder.with.dots/a.md"]),
            (&["Archive/ "], &folder),
            (&["ARCHIVE/"], &folder),
            (&["/^archive\\/old/"], &["Archive/Old.md"]),
            (&["\tArchive/"], &folder),
            (&["/ Old/"], &["Archive Old.md"]),
            (&["./Archive"], &[]),
            (&["Archive\\"], &[]),
            (&["//"], &[]),
            (&["/.*/"], PATHS),
        ];
        for (filters, want) in rows {
            assert_eq!(excluded(filters), *want, "filters {filters:?}");
        }
    }

    #[test]
    fn a_broken_regex_leaves_the_other_rules_working() {
        let f = ExcludeFilters::new(&["/[/", "Archive/"]);
        assert!(f.is_excluded("Archive/Old.md"));
        assert!(!f.is_excluded("Keep.md"));
        assert!(ExcludeFilters::new(&["/[/", "", "  "]).is_empty());
    }
}
