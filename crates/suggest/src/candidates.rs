//! What the vault offers for a query.
//!
//! The link suggester's list is Obsidian's `getLinkSuggestions()`: every
//! file and every alias, and — unlike the quick switcher — no unresolved
//! link targets. An empty query is ordered by modification time, newest
//! first; a query is fuzzy matched.

use crate::trigger::{Kind, Triggered};
use std::ops::Range;
use tft_cache::{frontmatter_aliases, MetadataCache};
use tft_formats::files::VaultFile;
use tft_formats::FileKind;
use tft_markdown::{parse_linktext, Subpath};
use tft_search::{fuzzy_match, ExcludeFilters};

/// Obsidian's limit on every suggester.
pub const LIMIT: usize = 100;

/// What the vault looks like to the suggester: the file list, the metadata
/// cache and the note the link is being written in.
pub struct Vault<'a> {
    pub files: &'a [VaultFile],
    pub cache: &'a MetadataCache,
    /// The vault path of the note being edited.
    pub source: &'a str,
    /// `showUnsupportedFiles`: whether files TFT has no view for are offered.
    pub show_unsupported: bool,
    /// `userIgnoreFilters`: the files a query offers last, and an empty
    /// query not at all.
    pub excluded: &'a ExcludeFilters,
}

/// What accepting a row links to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    /// A file in the vault, by vault path.
    File { path: String },
    /// An alias of a file; the alias becomes the link's display text.
    Alias { path: String, alias: String },
    /// A heading in a file. `path` is empty for a heading in the note being
    /// edited (`[[#`).
    Heading {
        path: String,
        heading: String,
        level: u8,
    },
    /// A tag, without its `#`.
    Tag { tag: String },
    /// The query as typed: a note that does not exist yet, or display text
    /// after a `|` that is not one of the target's aliases.
    Literal,
}

/// One row of the popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub item: Item,
    /// What the row reads.
    pub label: String,
    /// The muted text at the end of the row.
    pub detail: Option<String>,
    /// Byte ranges of `label` that the query matched.
    pub ranges: Vec<Range<usize>>,
    /// A file under Excluded files: drawn muted, Obsidian's `mod-downranked`.
    pub downranked: bool,
}

impl Suggestion {
    fn new(item: Item, label: String, detail: Option<String>) -> Suggestion {
        Suggestion {
            item,
            label,
            detail,
            ranges: Vec::new(),
            downranked: false,
        }
    }
}

/// A markdown file's path without `.md`, which is what the link suggester
/// matches and shows; other files keep their extension.
fn display_path(path: &str) -> &str {
    if FileKind::from_path(path).is_markdown() {
        path.strip_suffix(".md")
            .or_else(|| path.strip_suffix(".MD"))
            .unwrap_or(path)
    } else {
        path
    }
}

fn folder_detail(path: &str) -> Option<String> {
    path.rsplit_once('/').map(|(dir, _)| dir.to_string())
}

/// The rows to offer for `t`, at most [`LIMIT`] of them.
pub fn suggestions(t: &Triggered<'_>, v: &Vault<'_>) -> Vec<Suggestion> {
    let mut out = match t.kind {
        Kind::Link | Kind::Embed => link_suggestions(t.query, v),
        Kind::Tag => tag_suggestions(t.query, v),
    };
    out.truncate(LIMIT);
    out
}

/// The link suggester splits the one query itself: `Alpha#First` asks for a
/// heading and `Alpha|disp` for display text. Block-id queries have no rows.
fn link_suggestions(query: &str, v: &Vault<'_>) -> Vec<Suggestion> {
    let parsed = parse_linktext(query);
    if let Some(alias) = parsed.alias {
        return alias_suggestions(parsed.path, alias, v);
    }
    match parsed.subpath {
        Some(Subpath::Block(_)) => Vec::new(),
        Some(Subpath::Headings(headings)) => {
            heading_suggestions(parsed.path, headings.last().copied().unwrap_or(""), v)
        }
        None => file_suggestions(query.trim(), v),
    }
}

/// Every file and alias, by modification time while the query is empty and
/// fuzzy matched once it is not.
///
/// A file under Excluded files is left out of the empty query's list and
/// comes after every other match of a query, with `downranked` set; its
/// score is the match's less 10.
fn file_suggestions(query: &str, v: &Vault<'_>) -> Vec<Suggestion> {
    let mut scored: Vec<(f64, u64, Suggestion)> = Vec::new();
    for file in v.files {
        if file.kind == FileKind::Other && !v.show_unsupported {
            continue;
        }
        let downranked = v.excluded.is_excluded(&file.path);
        if downranked && query.is_empty() {
            continue;
        }
        let shown = display_path(&file.path);
        let push = |scored: &mut Vec<(f64, u64, Suggestion)>, item: Item, label: &str| {
            let detail = match &item {
                Item::Alias { path, .. } => Some(format!("alias of {}", display_path(path))),
                _ => folder_detail(&file.path),
            };
            if query.is_empty() {
                scored.push((
                    0.,
                    file.mtime,
                    Suggestion::new(item, label.to_string(), detail),
                ));
                return;
            }
            if let Some(m) = fuzzy_match(query, label) {
                let mut s = Suggestion::new(item, label.to_string(), detail);
                s.ranges = m.ranges;
                s.downranked = downranked;
                scored.push((m.score, file.mtime, s));
            }
        };
        push(
            &mut scored,
            Item::File {
                path: file.path.clone(),
            },
            shown,
        );
        if let Some(meta) = v.cache.file(&file.path) {
            for alias in frontmatter_aliases(meta) {
                push(
                    &mut scored,
                    Item::Alias {
                        path: file.path.clone(),
                        alias: alias.clone(),
                    },
                    &alias,
                );
            }
        }
    }
    // An alias scores just below its file, and the newest file wins a tie.
    scored.sort_by(|a, b| {
        a.2.downranked
            .cmp(&b.2.downranked)
            .then_with(|| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal))
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| a.2.label.cmp(&b.2.label))
    });
    let mut out: Vec<Suggestion> = scored.into_iter().map(|(_, _, s)| s).collect();
    // A query nothing matches offers to link it as typed; no file is created
    // until the link is followed.
    if out.is_empty() && !query.is_empty() {
        out.push(Suggestion::new(
            Item::Literal,
            query.to_string(),
            Some("Not created yet".to_string()),
        ));
    }
    out
}

/// The headings of the note the query points at, in document order. An
/// empty path means the note being edited (`[[#`).
fn heading_suggestions(path: &str, query: &str, v: &Vault<'_>) -> Vec<Suggestion> {
    let Some(target) = target_note(path, v) else {
        return Vec::new();
    };
    let Some(meta) = v.cache.file(&target) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for h in &meta.headings {
        let item = Item::Heading {
            path: if path.is_empty() {
                String::new()
            } else {
                target.clone()
            },
            heading: h.heading.clone(),
            level: h.level,
        };
        let mut s = Suggestion::new(item, h.heading.clone(), Some("#".repeat(h.level as usize)));
        if !query.is_empty() {
            match fuzzy_match(query, &h.heading) {
                Some(m) => s.ranges = m.ranges,
                None => continue,
            }
        }
        out.push(s);
    }
    out
}

/// The note a `#` or `#^` query points at: the one named, or the one being
/// edited when the path is empty.
fn target_note(path: &str, v: &Vault<'_>) -> Option<String> {
    if path.is_empty() {
        Some(v.source.to_string())
    } else {
        v.cache.resolve(path, v.source).map(str::to_string)
    }
}

/// The target's aliases, or the text typed after the `|` as display text.
fn alias_suggestions(path: &str, typed: &str, v: &Vault<'_>) -> Vec<Suggestion> {
    let mut out = Vec::new();
    if let Some(target) = v.cache.resolve(path, v.source) {
        let target = target.to_string();
        if let Some(meta) = v.cache.file(&target) {
            for alias in frontmatter_aliases(meta) {
                let mut s = Suggestion::new(
                    Item::Alias {
                        path: target.clone(),
                        alias: alias.clone(),
                    },
                    alias.clone(),
                    Some("alias".to_string()),
                );
                if !typed.is_empty() {
                    match fuzzy_match(typed, &alias) {
                        Some(m) => s.ranges = m.ranges,
                        None => continue,
                    }
                }
                out.push(s);
            }
        }
    }
    if out.is_empty() && !typed.is_empty() {
        out.push(Suggestion::new(
            Item::Literal,
            typed.to_string(),
            Some("display text".to_string()),
        ));
    }
    out
}

/// Every tag in the vault, parent segments included, alphabetically.
fn tag_suggestions(query: &str, v: &Vault<'_>) -> Vec<Suggestion> {
    let mut names: Vec<&str> = Vec::new();
    for name in v.cache.tags().keys() {
        names.push(name);
    }
    // `project/alpha` also offers `project`; the tag pane counts them the
    // same way.
    let mut all: Vec<String> = Vec::new();
    for name in &names {
        let mut at = 0;
        while let Some(ix) = name[at..].find('/') {
            all.push(name[..at + ix].to_string());
            at += ix + 1;
        }
        all.push((*name).to_string());
    }
    all.sort();
    all.dedup();
    let mut out = Vec::new();
    for tag in all {
        let count = v.cache.tags().get(&tag).map(|t| t.count);
        let mut s = Suggestion::new(
            Item::Tag { tag: tag.clone() },
            tag.clone(),
            count.map(|c| c.to_string()),
        );
        if !query.is_empty() {
            match fuzzy_match(query, &tag) {
                Some(m) => s.ranges = m.ranges,
                None => continue,
            }
        }
        out.push(s);
    }
    if !query.is_empty() {
        out.sort_by(|a, b| {
            a.label
                .len()
                .cmp(&b.label.len())
                .then(a.label.cmp(&b.label))
        });
    }
    out
}
