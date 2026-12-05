//! What a file-backed view exposes to the workspace that saves it.
//!
//! This is the view's save state, not a pane's document lifecycle. The pane
//! contract (`PaneDocument`) loads, reloads, renames and opens documents and
//! needs `gpui::App`; this trait only reports whether and what to write.

/// The view side of a document save. The workspace owns the path check, the
/// write and the conflict rule; the view owns its file text and dirty state.
pub trait DocumentState {
    fn path(&self) -> Option<String>;
    fn is_dirty(&self) -> bool;
    /// The file text to write for the document as it stands.
    fn text_to_write(&self) -> String;
    /// Whether the file still holds what this view last read or wrote.
    fn unchanged(&self, on_disk: &str) -> bool;
    /// The workspace wrote the document: `on_disk` is what the file holds.
    fn mark_saved(&mut self, on_disk: &str);
}

/// The result every backend reports for a document save. Revisions are
/// opaque host tokens (a local file has none; Drive has an ETag).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Saved { revision: Option<String> },
    Conflict,
    Missing,
}
