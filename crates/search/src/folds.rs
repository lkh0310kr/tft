//! Fold state for a search result list, shared by the Desktop and Web views.

use std::collections::HashSet;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchFolds {
    collapse_all: bool,
    /// Files whose fold differs from `collapse_all`, keyed by path.
    toggled: HashSet<String>,
}

impl SearchFolds {
    pub fn collapse_all(&self) -> bool {
        self.collapse_all
    }

    pub fn is_collapsed(&self, path: &str) -> bool {
        self.collapse_all ^ self.toggled.contains(path)
    }

    pub fn toggle(&mut self, path: &str) {
        if !self.toggled.remove(path) {
            self.toggled.insert(path.to_owned());
        }
    }

    /// Every file starts folded (`on`) or open, forgetting per-file overrides.
    pub fn set_collapse_all(&mut self, on: bool) {
        self.collapse_all = on;
        self.toggled.clear();
    }

    /// Forgets per-file overrides but keeps the collapse-all default, as a
    /// new query does.
    pub fn clear_toggled(&mut self) {
        self.toggled.clear();
    }

    /// Drops overrides for files the new results no longer contain.
    pub fn retain_live(&mut self, live: impl Fn(&str) -> bool) {
        self.toggled.retain(|path| live(path));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toggle_differs_from_collapse_all_and_a_new_query_keeps_the_default() {
        let mut folds = SearchFolds::default();
        folds.set_collapse_all(true);
        assert!(folds.is_collapsed("A.md"));
        folds.toggle("A.md");
        assert!(!folds.is_collapsed("A.md"));
        folds.clear_toggled();
        assert!(folds.is_collapsed("A.md"));
        folds.set_collapse_all(false);
        assert!(!folds.is_collapsed("A.md"));
    }
}
