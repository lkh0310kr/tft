//! Desktop's quick-switcher data and effects around the shared view.

use super::Workspace;
use gpui::{Context, Window};

impl Workspace {
    /// Opens the quick switcher pre-filled with `query`.
    pub fn open_switcher(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_editor_suggest(cx);
        let candidates = self
            .vault_session
            .state
            .as_ref()
            .map(|state| crate::switcher::candidates(state))
            .unwrap_or_default();
        let recent = self.layout_persistence.recent_files().to_vec();
        tft_app::quick_switcher::open(
            &self.switcher,
            &mut self.state.switcher,
            candidates,
            recent,
            query,
            window,
            cx,
        );
        cx.notify();
    }

    #[allow(dead_code)] // called by impl_quick_switcher_effects!
    pub(super) fn quick_switcher_open_path(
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
        self.state.model.sidebar.show();
        self.files.update(cx, |files, cx| files.reveal(&path, cx));
    }

    #[allow(dead_code)] // called by impl_quick_switcher_effects!
    pub(super) fn quick_switcher_focus_after_close(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = self.mode();
        self.set_mode(mode, window, cx);
    }
}

tft_app::impl_quick_switcher_effects!(Workspace);
