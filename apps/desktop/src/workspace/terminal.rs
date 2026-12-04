//! The terminal pane: spawning the shell, painting its view, and the tab that holds it.

use gpui::{px, App, Context, Edges, FocusHandle, Hsla, Subscription, Window};
use serde_json::{json, Value};
use tft_app::{place_new_tab, Tab};
use tft_terminal::{ColorPalette, TerminalConfig, TerminalLink, TerminalSession, TerminalTitle};

use super::Workspace;
use crate::pane::{PaneHost, PaneInstance, PaneKind, PaneScope, PaneSpec};
use crate::theme::Theme;

fn open_terminal(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.open_terminal(window, cx);
}

fn toggle_terminal(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.toggle_terminal(window, cx);
}

fn close_terminal(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.close_terminal(window, cx);
}

fn rename_terminal(workspace: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
    workspace.start_rename_terminal(window, cx);
}

pub(super) const PLUGIN: crate::plugin::Plugin = crate::plugin::Plugin {
    id: "terminal",
    manifest: crate::plugin::PluginManifest {
        panes: &[crate::plugin::PaneContribution {
            kind: PaneKind::TERMINAL,
            spec: PaneSpec::new(PaneScope::PerTab)
                .leaf(crate::pane::PaneLeaf::Empty)
                .missing("The terminal is not running"),
            factory: None,
        }],
        commands: &[
            crate::plugin::CommandContribution {
                id: "terminal:open",
                run: crate::plugin::CommandRun::Shell(open_terminal),
            },
            crate::plugin::CommandContribution {
                id: "terminal:new",
                run: crate::plugin::CommandRun::Shell(open_terminal),
            },
            crate::plugin::CommandContribution {
                id: "terminal:toggle",
                run: crate::plugin::CommandRun::Shell(toggle_terminal),
            },
            crate::plugin::CommandContribution {
                id: "terminal:close",
                run: crate::plugin::CommandRun::Shell(close_terminal),
            },
            crate::plugin::CommandContribution {
                id: "terminal:rename",
                run: crate::plugin::CommandRun::Shell(rename_terminal),
            },
        ],
    },
};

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

    /// Starts the shell for `tab_id`. The pane instance owns the session, so
    /// dropping the instance is what ends the shell.
    pub(super) fn ensure_terminal(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        if self.panes.is_alive(PaneKind::TERMINAL, tab_id, cx) {
            return;
        }
        self.panes.remove_tab(PaneKind::TERMINAL, tab_id);
        let theme = cx.global::<Theme>().clone();
        let config = terminal_config(&theme);
        let cwd = self
            .vault_root()
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        match TerminalSession::spawn(&cwd, None, config, cx) {
            Ok(session) => {
                let view = session.view().clone();
                let subscription =
                    cx.subscribe(&view, move |this, _, event: &TerminalTitle, cx| {
                        this.apply_terminal_title(tab_id, &event.0, cx);
                    });
                let link_subscription = cx.subscribe(&view, |this, _, event: &TerminalLink, cx| {
                    this.open_terminal_link(event.target.clone(), event.cwd.clone(), cx);
                });
                self.panes.insert_tab(
                    tab_id,
                    Box::new(TerminalInstance::new(
                        session,
                        vec![subscription, link_subscription],
                    )),
                );
            }
            Err(err) => self.report(format!("Could not open the terminal: {err}"), cx),
        }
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
    fn open_terminal_link(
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

    /// An OSC 0/2 title from a terminal: write it into every tab holding that
    /// session, so the strip, view header and window title all follow it.
    fn apply_terminal_title(&mut self, tab_id: u64, title: &str, cx: &mut Context<Self>) {
        for tab in self.active_group_state.tabs.iter_mut() {
            if tab.id == tab_id && tab.mode == PaneKind::TERMINAL && !tab_title_locked(tab) {
                set_tab_title(tab, title);
            }
        }
        for group in self.groups.iter_mut() {
            for tab in group.state.tabs.iter_mut() {
                if tab.id == tab_id && tab.mode == PaneKind::TERMINAL && !tab_title_locked(tab) {
                    set_tab_title(tab, title);
                }
            }
        }
        cx.notify();
    }
}

/// The terminal's colours, from the same tokens the rest of the app paints
/// with. Bright colours reuse the normal ones; text tokens cover white/black.
pub(super) fn terminal_colors(theme: &Theme) -> ColorPalette {
    let to_rgb = |c: Hsla| {
        let c = gpui::Rgba::from(c);
        let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
        (b(c.r), b(c.g), b(c.b))
    };
    let t = &theme.tokens;
    let (bg_r, bg_g, bg_b) = to_rgb(t.background_primary);
    let (fg_r, fg_g, fg_b) = to_rgb(t.text_normal);
    let (muted_r, muted_g, muted_b) = to_rgb(t.text_muted);
    let (red_r, red_g, red_b) = to_rgb(t.color_red);
    let (green_r, green_g, green_b) = to_rgb(t.color_green);
    let (yellow_r, yellow_g, yellow_b) = to_rgb(t.color_yellow);
    let (blue_r, blue_g, blue_b) = to_rgb(t.color_blue);
    let (magenta_r, magenta_g, magenta_b) = to_rgb(t.color_purple);
    let (cyan_r, cyan_g, cyan_b) = to_rgb(t.color_cyan);
    let (cursor_r, cursor_g, cursor_b) = to_rgb(t.interactive_accent);
    ColorPalette::builder()
        .background(bg_r, bg_g, bg_b)
        .foreground(fg_r, fg_g, fg_b)
        .cursor(cursor_r, cursor_g, cursor_b)
        .black(bg_r, bg_g, bg_b)
        .red(red_r, red_g, red_b)
        .green(green_r, green_g, green_b)
        .yellow(yellow_r, yellow_g, yellow_b)
        .blue(blue_r, blue_g, blue_b)
        .magenta(magenta_r, magenta_g, magenta_b)
        .cyan(cyan_r, cyan_g, cyan_b)
        .white(muted_r, muted_g, muted_b)
        .bright_black(muted_r, muted_g, muted_b)
        .bright_red(red_r, red_g, red_b)
        .bright_green(green_r, green_g, green_b)
        .bright_yellow(yellow_r, yellow_g, yellow_b)
        .bright_blue(blue_r, blue_g, blue_b)
        .bright_magenta(magenta_r, magenta_g, magenta_b)
        .bright_cyan(cyan_r, cyan_g, cyan_b)
        .bright_white(fg_r, fg_g, fg_b)
        .build()
}

fn terminal_config(theme: &Theme) -> TerminalConfig {
    TerminalConfig {
        cols: 80,
        rows: 24,
        font_family: theme.mono_font.to_string(),
        font_size: px(theme.base_font_size),
        scrollback: 10_000,
        line_height_multiplier: 1.2,
        padding: Edges::all(px(8.)),
        colors: terminal_colors(theme),
        shell: None,
        env: Vec::new(),
        login_shell: true,
        cursor_blink: true,
        copy_on_select: false,
        option_as_meta: true,
        bell: true,
    }
}

pub struct TerminalInstance {
    session: TerminalSession,
    _subscriptions: Vec<Subscription>,
}

impl TerminalInstance {
    fn new(session: TerminalSession, subscriptions: Vec<Subscription>) -> Self {
        Self {
            session,
            _subscriptions: subscriptions,
        }
    }
}

impl PaneInstance for TerminalInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::TERMINAL
    }

    fn view(&self) -> gpui::AnyView {
        self.session.view().clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.session.view().read(cx).focus_handle().clone()
    }

    fn refresh(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}

    fn alive(&self, _cx: &App) -> bool {
        !self.session.has_exited()
    }

    fn type_input(&mut self, text: &str, window: &mut Window, cx: &mut App) -> bool {
        self.session.write(text, window, cx);
        true
    }

    fn theme_changed(&mut self, cx: &mut App) {
        let theme = cx.global::<Theme>().clone();
        let mut config = self.session.config(cx).clone();
        config.font_family = theme.mono_font.to_string();
        config.colors = terminal_colors(&theme);
        self.session.update_config(config, cx);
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
