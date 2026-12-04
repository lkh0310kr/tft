//! The data contract between a TFT feature plugin and its host.
//!
//! The host defines its pane factory and shell-command types; this crate
//! carries the plugin's manifest without naming either.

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

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyView, App, Bounds, FocusHandle, Modifiers, Pixels, Point};
use serde_json::Value;
use tft_app::vault_state::VaultState;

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
    /// Context-scoped keys the plugin binds, e.g. Graph's zoom keys.
    pub bind_keys: Option<fn(&mut App)>,
}

/// One feature module.
#[derive(Clone, Copy)]
pub struct Plugin<F: 'static> {
    pub id: &'static str,
    pub manifest: PluginManifest<F>,
}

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
    /// A tab-owned view changed the title it wants on its tab.
    TabTitle {
        tab: u64,
        title: String,
    },
    /// A link in a pane, with the working directory that resolves it.
    OpenLink {
        target: String,
        cwd: Option<PathBuf>,
    },
    /// A document view changed and its tab should save it.
    Edited,
    /// A link in a document view.
    FollowLink {
        target: tft_app::reading::LinkTarget,
        new_tab: bool,
    },
    /// A document view's persisted viewport/state changed.
    ViewState {
        tab: u64,
        value: Value,
    },
    /// A document view asks the shell for an existing vault file.
    PickFiles {
        media: bool,
    },
}

/// The read-only host data a pane can see while it is borrowed from the
/// registry. It deliberately contains no registry or whole-Workspace handle.
/// A canvas scene and the view area it was drawn in, for image export.
pub struct CanvasExport {
    pub scene: Value,
    /// Pan x, pan y and zoom.
    pub viewport: (f64, f64, f64),
    /// The element's width and height.
    pub size: (f64, f64),
}

pub struct PaneHost<'a> {
    pub vault: Option<&'a Arc<VaultState>>,
    pub requests: Option<&'a mut Vec<PaneRequest>>,
}

/// A shell action a pane asks for while handling a command. The host applies
/// these after the pane borrow ends; a pane never calls the Workspace back.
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

/// What the host knows when it creates a pane. Document factories ignore
/// most of it; a terminal needs `tab_id` for title routing and `vault_root`
/// for its shell's working directory.
#[derive(Clone, Debug, Default)]
pub struct PaneFactoryContext {
    pub tab_id: Option<u64>,
    pub vault_root: Option<PathBuf>,
}

pub type PaneFactory = fn(&mut App, &PaneFactoryContext) -> Option<Box<dyn PaneInstance>>;

/// One live pane instance, erased so the workspace never names its view type.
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
    /// Loads a file-backed document and its persisted view state.
    fn load_document(
        &mut self,
        _path: &str,
        _text: &str,
        _view_state: Option<&Value>,
        _host: &PaneHost<'_>,
        _cx: &mut App,
    ) {
    }
    fn release_document(&mut self, _cx: &mut App) {}
    /// Whether a file is currently on this pane.
    fn has_document(&self, _cx: &App) -> bool {
        false
    }
    fn document_view_state(&self, _cx: &App) -> Option<Value> {
        None
    }
    fn invalidate_document(&mut self, _path: &str, _cx: &mut App) {}
    fn flush_document(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
    fn document_matches(&self, _text: &str, _cx: &App) -> bool {
        false
    }
    /// Follows a rename: the document's own path and the links it draws.
    fn rename_document(&mut self, _from: &str, _to: &str, _cx: &mut App) {}
    /// Hands a picked vault file to the document view.
    fn pick_file(&mut self, _path: &str, _media: bool, _cx: &mut App) {}
    /// A JSON scene and view area for export.
    fn canvas_export(&self, _cx: &App) -> Option<CanvasExport> {
        None
    }
    /// The name of the focused child when it is more specific than the pane.
    fn focused_name(&self, window: &gpui::Window, cx: &App) -> Option<&'static str> {
        self.focus(cx).is_focused(window).then(|| self.focus_name())
    }
    fn take_events(&mut self, _cx: &mut App) -> Vec<PaneEvent> {
        Vec::new()
    }
    fn rerun(&mut self, _cx: &mut App) {}
    /// Writes any dirty document now. The host calls this when a save is due.
    fn flush(&mut self, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Makes the pane show `tab` (or hide when it has none for this pane).
    fn sync_tab(&mut self, _tab: Option<&tft_app::Tab>, _host: &PaneHost<'_>, _cx: &mut App) {}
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
    fn query(&self, _cx: &App) -> String {
        String::new()
    }
    fn set_query(&mut self, _query: &str, _cx: &mut App) {}
    fn document(&mut self) -> Option<&mut dyn PaneDocument> {
        None
    }
}
