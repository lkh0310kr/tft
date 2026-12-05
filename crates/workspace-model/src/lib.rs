//! Platform-independent workspace model types.

mod document;
pub use document::DocumentBinding;

use tft_formats::config::PagePreviewConfig;

/// A shared ordering choice used by vault file and search result views.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortOrder {
    #[default]
    Alphabetical,
    AlphabeticalReverse,
    ByModifiedTime,
    ByModifiedTimeReverse,
    ByCreatedTime,
    ByCreatedTimeReverse,
}

impl SortOrder {
    /// Every order, in the order the menu lists them.
    pub const ALL: [SortOrder; 6] = [
        SortOrder::Alphabetical,
        SortOrder::AlphabeticalReverse,
        SortOrder::ByModifiedTime,
        SortOrder::ByModifiedTimeReverse,
        SortOrder::ByCreatedTime,
        SortOrder::ByCreatedTimeReverse,
    ];

    /// The string `workspace.json` records.
    pub fn as_str(self) -> &'static str {
        match self {
            SortOrder::Alphabetical => "alphabetical",
            SortOrder::AlphabeticalReverse => "alphabeticalReverse",
            SortOrder::ByModifiedTime => "byModifiedTime",
            SortOrder::ByModifiedTimeReverse => "byModifiedTimeReverse",
            SortOrder::ByCreatedTime => "byCreatedTime",
            SortOrder::ByCreatedTimeReverse => "byCreatedTimeReverse",
        }
    }

    pub fn parse(s: &str) -> Option<SortOrder> {
        SortOrder::ALL.into_iter().find(|o| o.as_str() == s)
    }

    /// The menu's label.
    pub fn label(self) -> &'static str {
        match self {
            SortOrder::Alphabetical => "File name (A to Z)",
            SortOrder::AlphabeticalReverse => "File name (Z to A)",
            SortOrder::ByModifiedTime => "Modified time (new to old)",
            SortOrder::ByModifiedTimeReverse => "Modified time (old to new)",
            SortOrder::ByCreatedTime => "Created time (new to old)",
            SortOrder::ByCreatedTimeReverse => "Created time (old to new)",
        }
    }
}

#[cfg(test)]
mod sort_order_tests {
    use super::SortOrder;

    #[test]
    fn sort_order_values_keep_their_persisted_names_and_labels() {
        let values = [
            (
                SortOrder::Alphabetical,
                "alphabetical",
                "File name (A to Z)",
            ),
            (
                SortOrder::AlphabeticalReverse,
                "alphabeticalReverse",
                "File name (Z to A)",
            ),
            (
                SortOrder::ByModifiedTime,
                "byModifiedTime",
                "Modified time (new to old)",
            ),
            (
                SortOrder::ByModifiedTimeReverse,
                "byModifiedTimeReverse",
                "Modified time (old to new)",
            ),
            (
                SortOrder::ByCreatedTime,
                "byCreatedTime",
                "Created time (new to old)",
            ),
            (
                SortOrder::ByCreatedTimeReverse,
                "byCreatedTimeReverse",
                "Created time (old to new)",
            ),
        ];
        assert_eq!(SortOrder::ALL.len(), values.len());
        for (order, persisted, label) in values {
            assert_eq!(SortOrder::parse(persisted), Some(order));
            assert_eq!(order.as_str(), persisted);
            assert_eq!(order.label(), label);
        }
        assert_eq!(SortOrder::parse("unknown"), None);
    }
}

/// A tool pane's stable identity, shared by workspace state and plugin API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneKind(&'static str);

/// How many instances a plugin pane has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneScope {
    Singleton,
    PerTab,
}

/// Tab behavior shared by hosts for each pane kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaneTraits {
    pub tool: bool,
    pub link_opens_new_tab: bool,
    pub reuses_tab_for_document: bool,
    pub untitled: &'static str,
}

impl PaneKind {
    pub const EMPTY: Self = Self("empty");
    pub const EDITOR: Self = Self("editor");
    pub const PREVIEW: Self = Self("preview");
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
            "preview" => Some(Self::PREVIEW),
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

    pub fn traits(self) -> PaneTraits {
        match self {
            Self::GRAPH => PaneTraits {
                tool: true,
                link_opens_new_tab: false,
                reuses_tab_for_document: true,
                untitled: "Graph view",
            },
            Self::RADIAL_TREE => PaneTraits {
                tool: true,
                link_opens_new_tab: false,
                reuses_tab_for_document: true,
                untitled: "Radial tree",
            },
            Self::SEARCH => PaneTraits {
                tool: true,
                link_opens_new_tab: false,
                reuses_tab_for_document: true,
                untitled: "Search",
            },
            Self::TERMINAL => PaneTraits {
                tool: true,
                link_opens_new_tab: true,
                reuses_tab_for_document: false,
                untitled: "Terminal",
            },
            Self::BROWSER => PaneTraits {
                tool: true,
                link_opens_new_tab: true,
                reuses_tab_for_document: false,
                untitled: "Browser",
            },
            Self::EMPTY | Self::EDITOR => PaneTraits {
                tool: false,
                link_opens_new_tab: false,
                reuses_tab_for_document: false,
                untitled: "New tab",
            },
            other => PaneTraits {
                tool: false,
                link_opens_new_tab: false,
                reuses_tab_for_document: false,
                untitled: other.as_str(),
            },
        }
    }
}

/// Source pane identifiers used for page-preview policy and plugin hover events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PagePreviewSource {
    Reading,
    Editor,
    Files,
    TabHeader,
    Graph,
}

impl PagePreviewSource {
    pub fn requires_mod(self, config: &PagePreviewConfig) -> bool {
        match self {
            Self::Reading => config.preview.unwrap_or(false),
            Self::Editor => config.editor.unwrap_or(true),
            Self::Files => config.files.unwrap_or(true),
            Self::TabHeader => config.tab_header.unwrap_or(true),
            Self::Graph => config.graph.unwrap_or(true),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    Vertical,
    Horizontal,
}

impl SplitDirection {
    pub fn as_str(self) -> &'static str {
        match self {
            SplitDirection::Vertical => "vertical",
            SplitDirection::Horizontal => "horizontal",
        }
    }

    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("horizontal") => SplitDirection::Horizontal,
            _ => SplitDirection::Vertical,
        }
    }
}
