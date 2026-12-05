//! The identity and saved text of a file-backed document.
//!
//! A binding is data the view carries; `DocumentState` is the save contract
//! the workspace calls.

/// The vault path and the file text a view last read or wrote. Views whose
/// document is text (a canvas's JSON, a graph's settings) keep one of these
/// instead of a path and a saved copy of their own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocumentBinding {
    path: Option<String>,
    saved: String,
}

impl DocumentBinding {
    pub fn new(path: impl Into<String>, text: &str) -> Self {
        Self {
            path: Some(path.into()),
            saved: text.to_string(),
        }
    }

    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    pub fn saved(&self) -> &str {
        &self.saved
    }

    /// Points the binding at `path` with `text` as what is on disk.
    pub fn bind(&mut self, path: impl Into<String>, text: &str) {
        self.path = Some(path.into());
        self.saved = text.to_string();
    }

    pub fn clear(&mut self) {
        self.path = None;
        self.saved.clear();
    }

    /// The workspace wrote the document: `text` is what is on disk now.
    pub fn mark_saved(&mut self, text: &str) {
        self.saved = text.to_string();
    }

    /// Whether `text` is what this binding last read or wrote.
    pub fn unchanged(&self, text: &str) -> bool {
        self.saved == text
    }

    /// Follows a rename or move. Returns whether this document moved.
    pub fn rename(&mut self, from: &str, to: &str) -> bool {
        let Some(path) = self.path.as_deref() else {
            return false;
        };
        let Some(new) = renamed_path(path, from, to) else {
            return false;
        };
        self.path = Some(new);
        true
    }
}

/// Where an open document moves when `from` is renamed or moved to `to`:
/// the document itself, or one under a renamed folder.
fn renamed_path(path: &str, from: &str, to: &str) -> Option<String> {
    if path == from {
        Some(to.to_string())
    } else {
        path.strip_prefix(&format!("{from}/"))
            .map(|rest| format!("{to}/{rest}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_binding_tracks_its_path_and_saved_text() {
        let mut binding = DocumentBinding::default();
        assert_eq!(binding.path(), None);
        assert!(binding.unchanged(""));

        binding.bind("Boards/Board.canvas", "{}");
        assert_eq!(binding.path(), Some("Boards/Board.canvas"));
        assert!(binding.unchanged("{}"));
        assert!(!binding.unchanged("[]"));

        binding.mark_saved("[]");
        assert!(binding.unchanged("[]"));

        binding.clear();
        assert_eq!(binding.path(), None);
    }

    #[test]
    fn a_rename_carries_the_open_document() {
        let mut binding = DocumentBinding::new("Boards/Board.graph", "{}");
        assert!(binding.rename("Boards", "Projects"));
        assert_eq!(binding.path(), Some("Projects/Board.graph"));

        let mut binding = DocumentBinding::new("Board.graph", "{}");
        assert!(binding.rename("Board.graph", "Plan.graph"));
        assert_eq!(binding.path(), Some("Plan.graph"));

        let mut binding = DocumentBinding::new("Board.graph", "{}");
        assert!(!binding.rename("Other", "Elsewhere"));
        assert_eq!(binding.path(), Some("Board.graph"));
        assert!(
            !binding.rename("Board", "Plan"),
            "a prefix that is not a folder does not match"
        );
    }
}
