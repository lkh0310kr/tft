//! The terminal pane: spawning the shell, painting its view, and the tab that holds it.

use gpui::{App, Context, Window};
use serde_json::{json, Value};
use tft_app::{place_new_tab, Tab};

use super::Workspace;
use crate::pane::PaneKind;
use tft_plugin_api::PaneFactoryContext;

fn set_tab_title(tab: &mut Tab, title: &str) {
    let mut state = tab
        .view_state
        .take()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if title.is_empty() {
        state.shift_remove("title");
    } else {
        state.insert("title".into(), json!(title));
    }
    tab.view_state = Some(Value::Object(state));
}

fn tab_title_locked(tab: &Tab) -> bool {
    tab.view_state
        .as_ref()
        .and_then(|value| value.get("titleLocked"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// A name the user typed overrides the shell's own OSC 0/2 title until they
/// clear it, so a command that retitles its window cannot rename their tab.
fn set_tab_title_locked(tab: &mut Tab, locked: bool) {
    let mut state = tab
        .view_state
        .take()
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default();
    if locked {
        state.insert("titleLocked".into(), json!(true));
    } else {
        state.shift_remove("titleLocked");
    }
    tab.view_state = Some(Value::Object(state));
}

impl Workspace {
    pub(super) fn set_terminal_tab_title(
        &mut self,
        tab_id: u64,
        title: &str,
        cx: &mut Context<Self>,
    ) {
        let apply = |tabs: &mut Vec<Tab>| {
            for tab in tabs.iter_mut() {
                if tab.id == tab_id && tab.mode == PaneKind::TERMINAL && !tab_title_locked(tab) {
                    set_tab_title(tab, title);
                }
            }
        };
        apply(&mut self.active_group_state.tabs);
        for group in self.groups.iter_mut() {
            apply(&mut group.state.tabs);
        }
        cx.notify();
    }

    /// `terminal:open`: a new terminal tab with its own shell. Existing
    /// terminal tabs keep their sessions; invoke this again for another one.
    pub fn open_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_preview(cx);
        self.flush_save(cx);
        self.stash_active_tab(cx);
        let tab = Tab::empty(PaneKind::TERMINAL);
        self.active_group_state.active_tab = place_new_tab(
            &mut self.active_group_state.tabs,
            self.active_group_state.active_tab,
            tab,
        );
        // `load_tab` starts the shell for the tab.
        self.load_tab(cx);
        self.focus_main(window, cx);
        cx.notify();
    }

    /// `terminal:toggle`: covers and reveals the terminal pane. Our terminal
    /// is a tab, so hiding it selects another tab in the group without
    /// ending the shell; invoking it again opens a terminal tab.
    pub fn toggle_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_group_state.mode() == PaneKind::TERMINAL {
            if let Some(ix) = self
                .active_group_state
                .tabs
                .iter()
                .position(|tab| tab.mode != PaneKind::TERMINAL)
            {
                self.activate_tab(ix, cx);
            }
            return;
        }
        self.open_terminal(window, cx);
    }

    /// `terminal:close`: ends the active terminal's shell and closes its tab.
    pub fn close_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_group_state.mode() != PaneKind::TERMINAL {
            return;
        }
        self.close_tab(self.active_group_state.active_tab, cx);
        self.focus_main(window, cx);
    }

    /// `terminal:rename`: asks for a name for the active terminal's tab.
    pub fn start_rename_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_group_state.mode() != PaneKind::TERMINAL {
            return;
        }
        let Some(tab) = self
            .active_group_state
            .tabs
            .get(self.active_group_state.active_tab)
        else {
            return;
        };
        let current = tab
            .view_state
            .as_ref()
            .and_then(|value| value.get("title"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| "Terminal".to_string());
        self.open_prompt(
            super::PendingOp::RenameTerminal,
            tft_app::prompt::PromptSpec {
                title: "Rename terminal".into(),
                input: Some(current),
                confirm: "Rename".into(),
                ..tft_app::prompt::PromptSpec::default()
            },
            window,
            cx,
        );
    }

    /// The prompt's answer for `terminal:rename`: every tab holding this
    /// session takes the name; an empty name hands the tab back to the
    /// shell's title.
    pub(super) fn rename_terminal_to(&mut self, title: &str, cx: &mut Context<Self>) {
        let Some(tab) = self
            .active_group_state
            .tabs
            .get(self.active_group_state.active_tab)
        else {
            return;
        };
        let tab_id = tab.id;
        let locked = !title.is_empty();
        let apply = |tabs: &mut Vec<Tab>| {
            for tab in tabs.iter_mut() {
                if tab.id == tab_id && tab.mode == PaneKind::TERMINAL {
                    set_tab_title(tab, title);
                    set_tab_title_locked(tab, locked);
                }
            }
        };
        apply(&mut self.active_group_state.tabs);
        for group in self.groups.iter_mut() {
            apply(&mut group.state.tabs);
        }
        cx.notify();
    }

    /// Starts the active terminal tab's shell when it has none, or when the
    /// last one exited.
    pub(super) fn ensure_terminal_for_active(&mut self, cx: &mut Context<Self>) {
        let Some(tab_id) = self
            .active_group_state
            .tabs
            .get(self.active_group_state.active_tab)
            .filter(|tab| tab.mode == PaneKind::TERMINAL)
            .map(|tab| tab.id)
        else {
            return;
        };
        self.ensure_terminal(tab_id, cx);
    }

    /// Starts the shell for `tab_id` through the terminal plugin's factory.
    pub(super) fn ensure_terminal(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if self.panes.is_alive(PaneKind::TERMINAL, tab_id, cx) {
            return;
        }
        self.panes.remove_tab(PaneKind::TERMINAL, tab_id);
        let context = PaneFactoryContext {
            tab_id: Some(tab_id),
            vault_root: self.vault_root(),
        };
        self.panes
            .ensure_tab(PaneKind::TERMINAL, tab_id, &context, cx);
    }

    /// The theme's colours and monospace face as the terminal's config. Each
    /// session keeps its own grid size; only colours and the font change.
    pub(super) fn refresh_terminal_theme(&mut self, cx: &mut App) {
        self.panes.theme_changed(cx);
    }

    /// Drops the shells of terminal tabs that are being closed.
    pub(super) fn close_terminal_tabs<'a>(&mut self, tabs: impl Iterator<Item = &'a Tab>) {
        let ids: Vec<u64> = tabs
            .filter(|tab| tab.mode == PaneKind::TERMINAL)
            .map(|tab| tab.id)
            .collect();
        for tab_id in ids {
            self.panes.remove_tab(PaneKind::TERMINAL, tab_id);
        }
    }

    /// A link or path clicked in the terminal: URLs go to the browser, paths
    /// open the note in TFT or the file in the desktop's default app. A
    /// relative path resolves against the shell's OSC 7 working directory
    /// first, then the vault root.
    pub(super) fn open_terminal_link(
        &mut self,
        target: String,
        cwd: Option<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let target = target
            .strip_prefix("file://")
            .unwrap_or(&target)
            .to_string();
        let external = ["http://", "https://", "mailto:", "obsidian://"];
        if external.iter().any(|prefix| target.starts_with(prefix)) {
            cx.open_url(&target);
            return;
        }
        let path = std::path::Path::new(&target);
        let relative = !path.is_absolute() && !target.starts_with("~/");
        if relative {
            // Where the command ran comes first: `cat docs/Note.md` is the
            // shell's docs, not necessarily the vault's.
            if let Some(cwd) = cwd.as_deref() {
                let joined = cwd.join(path);
                if self.open_terminal_path(&joined, cx) {
                    return;
                }
            }
            if self.open_by_name(&target, cx) {
                return;
            }
            if let Some(path) = self.vault_file_path(&target) {
                self.open_file(path, None, cx);
                return;
            }
        }
        if path.is_absolute() {
            if let Some(root) = self.vault_root() {
                if let Ok(relative) = path.strip_prefix(&root) {
                    if let Some(path) = self.vault_file_path(&relative.to_string_lossy()) {
                        self.open_file(path, None, cx);
                        return;
                    }
                }
            }
            if self.open_terminal_path(path, cx) {
                return;
            }
        }
        let path = if let Some(rest) = target.strip_prefix("~/") {
            std::env::home_dir().map(|home| home.join(rest))
        } else {
            Some(std::path::PathBuf::from(&target))
        };
        if let Some(path) = path.filter(|path| path.exists()) {
            self.open_externally(&path, cx);
            return;
        }
        self.report(format!("Could not open {target}"), cx);
    }

    /// Opens an absolute path inside the vault as a note; outside it, with
    /// the desktop's default app.
    fn open_terminal_path(&mut self, path: &std::path::Path, cx: &mut Context<Self>) -> bool {
        if let Some(root) = self.vault_root() {
            if let Ok(relative) = path.strip_prefix(&root) {
                if let Some(note) = self.vault_file_path(&relative.to_string_lossy()) {
                    self.open_file(note, None, cx);
                    return true;
                }
            }
        }
        if path.exists() {
            self.open_externally(path, cx);
            return true;
        }
        false
    }

    fn open_externally(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let mut command = if cfg!(target_os = "macos") {
            std::process::Command::new("open")
        } else if cfg!(target_os = "windows") {
            let mut command = std::process::Command::new("cmd");
            command.args(["/C", "start", ""]);
            command
        } else {
            std::process::Command::new("xdg-open")
        };
        if let Err(err) = command
            .arg(path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
        {
            self.report(format!("Could not open {}: {err}", path.display()), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{set_tab_title, set_tab_title_locked, tab_title_locked};
    use tft_app::{PaneKind, Tab};

    #[test]
    fn a_terminal_tab_title_remembers_when_the_user_set_it() {
        let mut tab = Tab::empty(PaneKind::TERMINAL);
        set_tab_title(&mut tab, "build");
        assert_eq!(
            tab.view_state.as_ref().and_then(|s| s.get("title")),
            Some(&serde_json::json!("build"))
        );
        assert!(!tab_title_locked(&tab));

        set_tab_title_locked(&mut tab, true);
        assert!(tab_title_locked(&tab));
        set_tab_title_locked(&mut tab, false);
        assert!(!tab_title_locked(&tab));
    }

    #[test]
    fn an_empty_title_hands_the_tab_back_to_the_shell() {
        let mut tab = Tab::empty(PaneKind::TERMINAL);
        set_tab_title(&mut tab, "build");
        set_tab_title(&mut tab, "");
        assert!(tab
            .view_state
            .as_ref()
            .and_then(|s| s.get("title"))
            .is_none());
    }
}
