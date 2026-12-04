//! The command list the command palette ranks: stable ids, names and hotkeys.
//! It is free of UI so both hosts and the palette tests can share it.

use std::cmp::Ordering;
use std::ops::Range;
use tft_search::fuzzy_match;

/// A command as the command palette lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandEntry {
    pub id: String,
    /// The palette name, `Plugin: name` for a plugin's command.
    pub name: String,
    /// The hotkeys as the palette draws them (`Ctrl + B`).
    pub hotkeys: Vec<String>,
}

/// One row of a command list: an index into the entries, and the byte
/// ranges of its name the query matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ranked {
    pub index: usize,
    pub ranges: Vec<Range<usize>>,
}

/// The order the command palette lists commands in.
///
/// An empty query lists the pinned commands in the caller's order, then
/// the commands run recently (most recent first), then every
/// other command by name. A query keeps the commands whose name it fuzzy
/// matches, best score first, a shorter name first between equal scores,
/// and by name after that. Ids in `pinned` or `recent` that are not in
/// `commands` are skipped.
pub fn rank_commands(
    commands: &[CommandEntry],
    pinned: &[String],
    recent: &[String],
    query: &str,
) -> Vec<Ranked> {
    let mut by_name: Vec<usize> = (0..commands.len()).collect();
    by_name.sort_by(|&a, &b| name_order(&commands[a].name, &commands[b].name));
    let query = query.trim();
    if query.is_empty() {
        let mut out: Vec<usize> = Vec::with_capacity(commands.len());
        let index_of = |id: &str| commands.iter().position(|c| c.id == id);
        for id in pinned.iter().chain(recent) {
            if let Some(ix) = index_of(id) {
                if !out.contains(&ix) {
                    out.push(ix);
                }
            }
        }
        let head = out.clone();
        out.extend(by_name.into_iter().filter(|ix| !head.contains(ix)));
        return out
            .into_iter()
            .map(|index| Ranked {
                index,
                ranges: Vec::new(),
            })
            .collect();
    }
    let mut scored: Vec<(f64, Ranked)> = by_name
        .into_iter()
        .filter_map(|index| {
            let m = fuzzy_match(query, &commands[index].name)?;
            Some((
                m.score,
                Ranked {
                    index,
                    ranges: m.ranges,
                },
            ))
        })
        .collect();
    // Stable, so names that tie on score and length stay in name order.
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                commands[a.1.index]
                    .name
                    .len()
                    .cmp(&commands[b.1.index].name.len())
            })
    });
    scored.into_iter().map(|(_, r)| r).collect()
}

/// Command names in the order Obsidian's lists put them: case ignored,
/// whitespace before punctuation before digits before letters (so
/// `Bookmark all tabs...` comes before `Bookmark...`, and `Copy current
/// file path` before `Copy TFT URL`), then lower case before upper.
pub fn name_order(a: &str, b: &str) -> Ordering {
    fn class(c: char) -> u8 {
        if c.is_whitespace() {
            0
        } else if c.is_alphabetic() {
            3
        } else if c.is_numeric() {
            2
        } else {
            1
        }
    }
    let key = |s: &str| -> Vec<(u8, char)> {
        s.chars()
            .flat_map(|c| c.to_lowercase().map(move |l| (class(c), l)))
            .collect()
    };
    key(a).cmp(&key(b)).then_with(|| {
        // Lower case first where the letters are the same.
        let lower_first = |s: &str| -> Vec<bool> { s.chars().map(|c| c.is_uppercase()).collect() };
        lower_first(a).cmp(&lower_first(b))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str) -> CommandEntry {
        CommandEntry {
            id: id.into(),
            name: name.into(),
            hotkeys: Vec::new(),
        }
    }

    #[test]
    fn pinned_then_recent_then_by_name() {
        let commands = vec![
            entry("c", "Toggle highlight"),
            entry("a", "Add alias"),
            entry("t", "Insert table"),
            entry("b", "Toggle bold"),
            entry("x", "Close window"),
        ];
        let names = |pinned: &[String], recent: &[String]| -> Vec<String> {
            rank_commands(&commands, pinned, recent, "")
                .into_iter()
                .map(|r| commands[r.index].name.clone())
                .collect()
        };
        assert_eq!(
            names(&[], &[]),
            [
                "Add alias",
                "Close window",
                "Insert table",
                "Toggle bold",
                "Toggle highlight"
            ]
        );
        // Pinned in the file's order, a recent one after them, an unknown
        // id skipped and a pinned one not repeated.
        assert_eq!(
            names(
                &["t".into(), "b".into(), "gone".into()],
                &["c".into(), "t".into()]
            ),
            [
                "Insert table",
                "Toggle bold",
                "Toggle highlight",
                "Add alias",
                "Close window"
            ]
        );
    }
}
