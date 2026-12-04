//! The contract between a TFT feature plugin and its host.
//!
//! A plugin returns one [`Plugin`] value: the panes it contributes and the
//! commands it owns. The shell installs the manifest in one pass and supplies
//! a [`ShellHost`] to the commands that need shell-level actions.

pub use tft_app::{PaneKind, PaneScope};

/// The header controls a pane asks the shell to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneHeader {
    None,
    /// The graph's radial-tree engine button.
    GraphEngine,
}

/// How `workspace.json` stores a tab that has no file.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PaneLeaf {
    /// An `empty` leaf.
    Empty,
    /// A `graph` leaf with its fork icon.
    Graph,
    /// A `browser` leaf with URL/title state.
    Browser,
    /// A leaf named after the kind, with empty state.
    Own,
}

impl PaneLeaf {
    pub const fn type_name(self, kind: PaneKind) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Graph => "graph",
            Self::Browser => "browser",
            Self::Own => kind.as_str(),
        }
    }
}

/// The host-only facts a pane declares when it registers.
#[derive(Clone, Copy)]
pub struct PaneSpec {
    pub scope: PaneScope,
    pub leaf: PaneLeaf,
    pub header: PaneHeader,
    /// What to say where the registered view is not up yet.
    pub missing: Option<&'static str>,
}

impl PaneSpec {
    pub const fn new(scope: PaneScope) -> Self {
        Self {
            scope,
            leaf: PaneLeaf::Own,
            header: PaneHeader::None,
            missing: None,
        }
    }

    pub const fn leaf(mut self, leaf: PaneLeaf) -> Self {
        self.leaf = leaf;
        self
    }

    pub const fn header(mut self, header: PaneHeader) -> Self {
        self.header = header;
        self
    }

    pub const fn missing(mut self, text: &'static str) -> Self {
        self.missing = Some(text);
        self
    }
}

/// The shell actions a plugin command may ask for.
pub trait ShellHost {
    /// Open a tab showing `kind`, or focus the one tool view that has one.
    fn open_pane(&mut self, kind: PaneKind);
    /// Toggle a tab showing `kind`.
    fn toggle_pane(&mut self, kind: PaneKind);
    /// Close the active tab if it shows `kind`.
    fn close_pane(&mut self, kind: PaneKind);
    /// Ask the active pane of `kind` for a new name.
    fn rename_pane(&mut self, kind: PaneKind);
    fn open_file(&mut self, path: &str);
    fn report(&mut self, message: &str);
    /// Open the first file with `extension`, creating it from `contents`
    /// under `folder`/`name` when there is none.
    fn open_or_create_document(
        &mut self,
        folder: &str,
        name: &str,
        extension: &str,
        contents: &str,
    );
}

/// A command the shell host runs.
pub type ShellCommand = fn(&mut dyn ShellHost);

/// Where a command executes. Both arms are commands; this only says who
/// handles the id.
#[derive(Clone, Copy)]
pub enum CommandRun {
    /// The shell host runs it, usually because it creates or closes a tab.
    Shell(ShellCommand),
    /// The pane of this kind owns the handler.
    Pane(PaneKind),
}

/// One command a plugin contributes.
#[derive(Clone, Copy)]
pub struct CommandContribution {
    pub id: &'static str,
    pub run: CommandRun,
}

/// One pane a plugin contributes. `F` is the host's pane factory type, so a
/// plugin never names the host's concrete view types.
#[derive(Clone, Copy)]
pub struct PaneContribution<F: 'static> {
    pub kind: PaneKind,
    pub spec: PaneSpec,
    pub factory: Option<F>,
}

/// What a plugin contributes, in one value.
#[derive(Clone, Copy)]
pub struct PluginManifest<F: 'static> {
    pub panes: &'static [PaneContribution<F>],
    pub commands: &'static [CommandContribution],
}

/// One feature module.
#[derive(Clone, Copy)]
pub struct Plugin<F: 'static> {
    pub id: &'static str,
    pub manifest: PluginManifest<F>,
}

use std::any::Any;

use gpui::{AnyView, App, Bounds, FocusHandle, Modifiers, Pixels, Point};
use serde_json::Value;
use tft_app::Tab;

/// A pointer over a pane's target, for the page preview.
#[derive(Clone)]
pub struct PaneHover {
    pub path: String,
    pub anchor: Bounds<Pixels>,
    pub modifiers: Modifiers,
}

/// Where an open-path request should land.
#[derive(Debug, Clone, Copy)]
pub enum OpenPathMode {
    /// Replace what the active tab shows.
    CurrentTab,
    /// Reuse the tab already showing the path, else open a new one.
    ExistingOrNewTab,
}

/// What a pane tells the shell, independent of the pane's implementation.
#[derive(Clone)]
pub enum PaneEvent {
    OpenPath {
        path: String,
        offset: Option<usize>,
        mode: OpenPathMode,
    },
    Hover {
        source: tft_app::page_preview::Source,
        hover: Option<PaneHover>,
    },
    ContextMenu {
        path: String,
        file_row: bool,
        position: Point<Pixels>,
    },
    /// "Copy search results": path and displayed name, in result order.
    CopyResults(Vec<(String, String)>),
    Dismiss,
    /// Something the user should see, in the shell's status surface.
    Report(String),
    /// A tab-owned view's persisted URL/title changed.
    TabState {
        tab: u64,
        url: String,
        title: String,
    },
    /// A page asked for another browser tab.
    OpenUrl {
        url: String,
        foreground: bool,
    },
    OpenExternal(String),
}

/// The host data a pane can see while it is borrowed from the registry.
///
/// `vault` is the host's vault value as an opaque service until the vault API
/// is narrow enough to name here. Panes that need it downcast; panes that do
/// not ignore it.
pub struct PaneHost<'a> {
    pub vault: Option<&'a dyn VaultService>,
    pub requests: Option<&'a mut Vec<PaneRequest>>,
}

/// The host's vault, as the pane host sees it. The concrete vault stays in
/// the host; panes that need it downcast through `as_any`.
pub trait VaultService: Any {
    fn as_any(&self) -> &dyn Any;
}

/// A shell action a pane asks for while handling a command.
pub enum PaneRequest {
    Open(PaneKind),
    Toggle(PaneKind),
    Close(PaneKind),
}

/// A pane's document lifecycle, when it owns a file-backed document.
pub trait PaneDocument {
    fn path(&self, cx: &App) -> Option<String>;
    fn unchanged(&self, cx: &App, on_disk: &str) -> bool;
    fn reload_document(&mut self, text: &str, cx: &mut App);
    fn rename_document(&mut self, from: &str, to: &str, cx: &mut App);
    fn open_document(&mut self, path: String, text: &str, cx: &mut App);
}

/// One live pane instance, erased so the shell never names its view type.
pub trait PaneInstance: 'static {
    fn kind(&self) -> PaneKind;
    fn view(&self) -> AnyView;
    fn focus(&self, cx: &App) -> FocusHandle;
    /// The name this pane answers to while it holds the keyboard.
    fn focus_name(&self) -> &'static str {
        self.kind().as_str()
    }
    fn describe(&self, cx: &App, limit: usize) -> Value {
        let _ = (cx, limit);
        Value::Null
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App);
    fn open_path(&mut self, _path: &str, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Handles a command id this pane owns, asking for shell actions through
    /// the host's request queue. `false` lets the next pane or the shell try.
    fn command(
        &mut self,
        _id: &str,
        _host: &mut PaneHost<'_>,
        _window: &mut gpui::Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        Vec::new()
    }
    fn rerun(&mut self, _cx: &mut App) {}
    fn query(&self, _cx: &App) -> String {
        String::new()
    }
    fn set_query(&mut self, _query: &str, _cx: &mut App) {}
    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        None
    }
    fn flush(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Makes the pane show `tab` (or hide when it has none for this pane).
    fn sync_tab(&mut self, _tab: Option<&Tab>, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Drops the view state belonging to a closed workspace tab.
    fn close_tab(&mut self, _tab_id: u64, _cx: &mut App) {}
    /// Drops every per-tab view not named in `keep`.
    fn prune_tabs(&mut self, _keep: &std::collections::HashSet<u64>, _cx: &mut App) {}
    /// Whether a per-tab pane is still running (a terminal's shell, say).
    fn alive(&self, _cx: &App) -> bool {
        true
    }
    /// Sends typed text to the pane's own input.
    fn type_input(&mut self, _text: &str, _window: &mut gpui::Window, _cx: &mut App) -> bool {
        false
    }
    /// Re-reads the global theme.
    fn theme_changed(&mut self, _cx: &mut App) {}
    /// Whether this pane's header control for `action` is selected.
    fn header_selected(&self, _action: PaneHeader, _cx: &App) -> bool {
        false
    }
    /// Runs a header control. The pane owns what the control does.
    fn header_action(
        &mut self,
        _action: PaneHeader,
        _window: &mut gpui::Window,
        _cx: &mut App,
    ) -> bool {
        false
    }
}

pub type PaneFactory = fn(&mut App) -> Option<Box<dyn PaneInstance>>;
