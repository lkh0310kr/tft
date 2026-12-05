//! Workspace transition that opens the note quick switcher.

use super::Workspace;
use gpui::{Context, Window};

impl Workspace {
    /// Opens the quick switcher pre-filled with `query`.
    pub fn open_switcher(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let recent = self.layout_persistence.recent_files().to_vec();
        self.close_editor_suggest(cx);
        self.switcher_state.open();
        if let Some(state) = self.vault_session.state.clone() {
            let candidates = crate::switcher::candidates(&state);
            self.switcher
                .update(cx, |s, cx| s.set_candidates(candidates, cx));
        }
        self.switcher
            .update(cx, |s, cx| s.open(recent, query, window, cx));
        cx.notify();
    }
}
