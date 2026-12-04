//! The host services a plugin command asks for.

use gpui::{Context, Window};
use tft_app::PaneKind;
use tft_formats::FileKind;
use tft_plugin_api::ShellHost;

use super::Workspace;

pub(super) struct Shell<'a, 'b> {
    workspace: &'a mut Workspace,
    window: &'a mut Window,
    cx: &'a mut Context<'b, Workspace>,
}

impl Workspace {
    pub(super) fn shell<'a, 'b>(
        &'a mut self,
        window: &'a mut Window,
        cx: &'a mut Context<'b, Self>,
    ) -> Shell<'a, 'b> {
        Shell {
            workspace: self,
            window,
            cx,
        }
    }
}

impl ShellHost for Shell<'_, '_> {
    fn open_pane(&mut self, kind: PaneKind) {
        match kind {
            PaneKind::SEARCH => self.workspace.show_search("", Some(self.window), self.cx),
            PaneKind::TERMINAL => self.workspace.open_terminal(self.window, self.cx),
            PaneKind::BROWSER => self.workspace.open_browser(self.window, self.cx),
            PaneKind::GRAPH => self.workspace.open_graph_view(self.window, self.cx),
            _ => {}
        }
    }

    fn toggle_pane(&mut self, kind: PaneKind) {
        match kind {
            PaneKind::TERMINAL => self.workspace.toggle_terminal(self.window, self.cx),
            PaneKind::BROWSER => self.workspace.toggle_browser(self.window, self.cx),
            _ => self.open_pane(kind),
        }
    }

    fn close_pane(&mut self, kind: PaneKind) {
        match kind {
            PaneKind::TERMINAL => self.workspace.close_terminal(self.window, self.cx),
            PaneKind::BROWSER => self.workspace.close_browser(self.window, self.cx),
            _ => {}
        }
    }

    fn rename_pane(&mut self, kind: PaneKind) {
        if kind == PaneKind::TERMINAL {
            self.workspace.start_rename_terminal(self.window, self.cx);
        }
    }

    fn open_file(&mut self, path: &str) {
        self.workspace.open_file(path.to_string(), None, self.cx);
    }

    fn report(&mut self, message: &str) {
        self.workspace.report(message.to_string(), self.cx);
    }

    fn open_or_create_document(
        &mut self,
        folder: &str,
        name: &str,
        extension: &str,
        contents: &str,
    ) {
        let Some(state) = self.workspace.vault_session.state.clone() else {
            return;
        };
        let existing = state
            .vault()
            .files()
            .iter()
            .find(|file| file.kind == FileKind::from_extension(extension))
            .map(|file| file.path.clone());
        let path = match existing {
            Some(path) => path,
            None => {
                let path = state.vault().available_path(folder, name, extension);
                if let Err(err) = state.vault().write_bytes(&path, contents.as_bytes()) {
                    self.report(&format!("Could not create {path}: {err}"));
                    return;
                }
                path
            }
        };
        self.open_file(&path);
    }
}
