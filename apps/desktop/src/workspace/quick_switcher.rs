//! The Desktop host contract for the shared quick switcher.

use super::Workspace;
use gpui::{Context, Entity, Window};
use tft_app::file_switcher::QuickSwitcherCandidate;
use tft_app::quick_switcher::{QuickSwitcher, QuickSwitcherHost, QuickSwitcherState};

impl QuickSwitcherHost for Workspace {
    fn quick_switcher(&self) -> &Entity<QuickSwitcher> {
        &self.switcher
    }

    fn quick_switcher_state(&mut self) -> &mut QuickSwitcherState {
        &mut self.switcher_state
    }

    fn quick_switcher_recent(&self) -> Vec<String> {
        self.layout_persistence.recent_files().to_vec()
    }

    fn quick_switcher_candidates(&self) -> Vec<QuickSwitcherCandidate> {
        self.vault_session
            .state
            .as_ref()
            .map(|state| crate::switcher::candidates(state))
            .unwrap_or_default()
    }

    fn prepare_quick_switcher(&mut self, cx: &mut Context<Self>) {
        self.close_editor_suggest(cx);
    }

    fn open_quick_switcher_path(
        &mut self,
        path: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.activate_open_path(&path, cx) {
            self.open_file(path.clone(), None, cx);
        }
        // The switcher can open a file inside a folded folder with the
        // sidebar hidden. Show it there too; the note keeps the keyboard.
        self.sidebar.show();
        self.files.update(cx, |files, cx| files.reveal(&path, cx));
    }

    fn focus_after_quick_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mode = self.mode();
        self.set_mode(mode, window, cx);
    }
}

impl Workspace {
    /// Opens the quick switcher pre-filled with `query`.
    pub fn open_switcher(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        tft_app::quick_switcher::open(self, query, window, cx);
        cx.notify();
    }
}
