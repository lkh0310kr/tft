//! The data contract between a TFT feature plugin and its host.
//!
//! The host defines its pane factory and shell-command types; this crate
//! carries the plugin's manifest without naming either.

mod services;
pub use services::{Capability, PaneServices};
pub use tft_cache;
pub use tft_domain;
pub use tft_file_tree;
pub use tft_formats;
pub use tft_markdown;
pub use tft_render;
pub use tft_search;
pub use tft_suggest;
pub use tft_vault;
pub use tft_workspace;

/// Stable identity of a workspace pane, used by layout state and plugin contributions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneKind(&'static str);

impl PaneKind {
    pub const EMPTY: Self = Self("empty");
    pub const EDITOR: Self = Self("editor");
    pub const MEDIA: Self = Self("media");
    pub const CANVAS: Self = Self("canvas");
    pub const PDF: Self = Self("pdf");
    pub const GRAPH: Self = Self("graph");
    pub const RADIAL_TREE: Self = Self("radial-tree");
    pub const SEARCH: Self = Self("search");
    pub const TERMINAL: Self = Self("terminal");
    pub const BROWSER: Self = Self("browser");

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    pub fn is_editing(self) -> bool {
        self == Self::EDITOR
    }

    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "editing" | "editor" => Some(Self::EDITOR),
            "empty" => Some(Self::EMPTY),
            "preview" | "media" => Some(Self::MEDIA),
            "canvas" => Some(Self::CANVAS),
            "pdf" => Some(Self::PDF),
            "graph" => Some(Self::GRAPH),
            "radial-tree" => Some(Self::RADIAL_TREE),
            "search" => Some(Self::SEARCH),
            "terminal" => Some(Self::TERMINAL),
            "browser" => Some(Self::BROWSER),
            _ => None,
        }
    }
}

/// Instance policy declared by a pane plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneScope {
    Singleton,
    PerTab,
}

/// Source identifiers shared by plugin hover events and host preview policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePreviewSource {
    Reading,
    Editor,
    Files,
    TabHeader,
    Graph,
}

/// The host-only facts a pane declares when it registers.
#[derive(Clone, Copy)]
pub struct PaneSpec {
    pub scope: PaneScope,
    /// The `workspace.json` leaf type for a tab with no file; the pane kind's
    /// name when absent.
    pub leaf_type: Option<&'static str>,
    /// The leaf's Lucide icon; a generic file icon when absent.
    pub leaf_icon: Option<&'static str>,
    /// What to say where the registered view is not up yet.
    pub missing: Option<&'static str>,
    /// Whether closing an empty pane should keep it in the session restore list.
    pub tool: bool,
    /// Whether opening a linked document from this pane starts a fresh tab.
    pub opens_links_new_tab: bool,
    /// Whether opening a document replaces this pane's tab.
    pub reuses_tab_for_document: bool,
    /// Default title for an empty tab in this pane.
    pub untitled: Option<&'static str>,
}

impl PaneSpec {
    pub const fn new(scope: PaneScope) -> Self {
        Self {
            scope,
            leaf_type: None,
            leaf_icon: None,
            missing: None,
            tool: false,
            opens_links_new_tab: false,
            reuses_tab_for_document: false,
            untitled: None,
        }
    }

    pub const fn leaf_type(mut self, name: &'static str) -> Self {
        self.leaf_type = Some(name);
        self
    }

    pub const fn leaf_icon(mut self, icon: &'static str) -> Self {
        self.leaf_icon = Some(icon);
        self
    }

    pub const fn missing(mut self, text: &'static str) -> Self {
        self.missing = Some(text);
        self
    }

    pub const fn tool(mut self) -> Self {
        self.tool = true;
        self
    }

    pub const fn opens_links_new_tab(mut self) -> Self {
        self.opens_links_new_tab = true;
        self
    }

    pub const fn reuses_tab_for_document(mut self) -> Self {
        self.reuses_tab_for_document = true;
        self
    }

    pub const fn untitled(mut self, title: &'static str) -> Self {
        self.untitled = Some(title);
        self
    }
}

use gpui::{AnyView, App, Bounds, FocusHandle, Modifiers, Pixels, Point};
use serde_json::Value;
use std::path::PathBuf;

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
    /// Context-scoped keys the plugin binds, e.g. a pane's zoom keys.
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

/// The tab fields a per-tab pane needs, without exposing the workspace model.
#[derive(Clone)]
pub struct PaneTab {
    pub id: u64,
    pub mode: PaneKind,
    pub view_state: Option<Value>,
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
        source: PagePreviewSource,
        hover: Option<PaneHover>,
    },
    ContextMenu {
        path: String,
        file_row: bool,
        position: Point<Pixels>,
    },
    Dismiss,
    /// Something the user should see, in the shell's status surface.
    Report(String),
    /// A tab-owned view's persisted URL/title changed.
    TabState {
        tab: u64,
        url: String,
        title: String,
    },
    /// A pane asked to open a URL in another tab.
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
        target: tft_render::LinkTarget,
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
    /// Text a pane wants on the clipboard.
    CopyText(String),
}

/// The read-only host data a pane can see while it is borrowed from the
/// registry. It deliberately contains no registry or whole-Workspace handle.
pub struct PaneHost<'a> {
    services: PaneServices,
    pub requests: Option<&'a mut Vec<PaneRequest>>,
}

impl PaneHost<'_> {
    pub fn new(requests: Option<&mut Vec<PaneRequest>>) -> PaneHost<'_> {
        PaneHost {
            services: PaneServices::default(),
            requests,
        }
    }

    /// Registers a service under its type for one pane kind.
    pub fn provide<T: ?Sized + Send + Sync + 'static>(
        &mut self,
        kind: PaneKind,
        service: std::sync::Arc<T>,
    ) {
        self.services.provide(kind, service);
    }

    /// Retrieves the calling plugin's service by its own contract type.
    pub fn capability<T: ?Sized + Send + Sync + 'static>(
        &self,
    ) -> Option<std::sync::Arc<Capability<T>>> {
        self.services.get()
    }

    /// Builds a host view containing only services assigned to `kind`.
    pub fn for_pane(&self, kind: PaneKind) -> PaneHost<'_> {
        PaneHost {
            services: self.services.for_pane(kind),
            requests: None,
        }
    }

    /// Like [`Self::for_pane`], while reborrowing the shell request queue for
    /// command handlers.
    pub fn for_pane_with_requests(&mut self, kind: PaneKind) -> PaneHost<'_> {
        PaneHost {
            services: self.services.for_pane(kind),
            requests: self.requests.as_deref_mut(),
        }
    }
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
/// most of it; a per-tab pane may need `tab_id`, and a process-backed pane
/// may need `vault_root` as its working directory.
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
    fn sync_tab(&mut self, _tab: Option<&PaneTab>, _host: &PaneHost<'_>, _cx: &mut App) {}
    /// Drops the view state belonging to a closed workspace tab.
    fn close_tab(&mut self, _tab_id: u64, _cx: &mut App) {}
    /// Drops every per-tab view not named in `keep`.
    fn prune_tabs(&mut self, _keep: &std::collections::HashSet<u64>, _cx: &mut App) {}
    /// Whether a per-tab pane is still running (a shell or other process).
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
