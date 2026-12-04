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
