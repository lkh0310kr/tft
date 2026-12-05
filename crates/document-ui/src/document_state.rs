//! What a file-backed view exposes to the workspace that saves it.

use gpui::App;

/// The view side of a document save. The workspace owns the path check, the
/// write and the conflict rule; the view owns its file text and dirty state.
pub trait DocumentState {
    fn path(&self, cx: &App) -> Option<String>;
    fn is_dirty(&self, cx: &App) -> bool;
    /// The file text to write for the document as it stands.
    fn text_to_write(&self, cx: &App) -> String;
    /// Whether the file still holds what this view last read or wrote.
    fn unchanged(&self, cx: &App, on_disk: &str) -> bool;
    /// The workspace wrote the document: `on_disk` is what the file holds.
    fn mark_saved(&mut self, cx: &mut App, on_disk: &str);
}
