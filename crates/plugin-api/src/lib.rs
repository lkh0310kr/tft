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

/// Where a command executes. `H` is the host's shell-handler type.
#[derive(Clone, Copy)]
pub enum CommandRun<H: 'static> {
    /// The shell host runs it, usually because it creates or closes a tab.
    Shell(H),
    /// The pane of this kind owns the handler.
    Pane(PaneKind),
}

/// One command a plugin contributes.
#[derive(Clone, Copy)]
pub struct CommandContribution<H: 'static> {
    pub id: &'static str,
    pub run: CommandRun<H>,
}

/// One pane a plugin contributes. `F` is the host's pane factory type.
#[derive(Clone, Copy)]
pub struct PaneContribution<F: 'static> {
    pub kind: PaneKind,
    pub spec: PaneSpec,
    pub factory: Option<F>,
}

/// What a plugin contributes, in one value.
#[derive(Clone, Copy)]
pub struct PluginManifest<F: 'static, H: 'static> {
    pub panes: &'static [PaneContribution<F>],
    pub commands: &'static [CommandContribution<H>],
}

/// One feature module.
#[derive(Clone, Copy)]
pub struct Plugin<F: 'static, H: 'static> {
    pub id: &'static str,
    pub manifest: PluginManifest<F, H>,
}
