use super::*;

#[derive(Clone)]
pub(super) struct SearchHit {
    pub(super) node: NodeId,
    pub(super) path: String,
    pub(super) name: String,
    pub(super) name_ranges: Vec<Range<usize>>,
    pub(super) snippets: Vec<tft_search::MatchLine>,
    pub(super) hits: Vec<Range<usize>>,
    pub(super) contents: Arc<String>,
    pub(super) match_count: usize,
    pub(super) mtime: u64,
    pub(super) ctime: u64,
}

pub(super) struct SearchDocument {
    pub(super) node: NodeId,
    pub(super) path: String,
    pub(super) contents: Arc<String>,
    pub(super) metadata: tft_cache::CachedMetadata,
    pub(super) mtime: u64,
    pub(super) ctime: u64,
}

#[derive(Clone)]
pub(super) struct QuickSwitcherHit {
    pub(super) node: NodeId,
    pub(super) path: String,
    pub(super) label: String,
    pub(super) alias: bool,
    pub(super) ranges: Vec<Range<usize>>,
    pub(super) downranked: bool,
}

#[derive(Clone)]
pub(super) struct FileTreeContextMenu {
    pub(super) position: Point<Pixels>,
    pub(super) node: Option<NodeId>,
    pub(super) key: String,
    pub(super) path: String,
    pub(super) is_folder: bool,
}

#[derive(Clone)]
pub(super) struct TabContextMenu {
    pub(super) position: Point<Pixels>,
    pub(super) group: u64,
    pub(super) index: usize,
}

#[derive(Clone)]
pub(super) struct EditorContextMenu {
    pub(super) group_id: u64,
    pub(super) editor: bool,
    pub(super) position: Point<Pixels>,
    pub(super) selection: String,
    pub(super) selected: bool,
    pub(super) link: Option<reading::LinkTarget>,
    pub(super) link_path: Option<String>,
    pub(super) drive_id: Option<String>,
}

#[derive(Clone, Copy)]
pub(super) enum EditorContextAction {
    OpenInNewTab,
    OpenToRight,
    AddLink,
    AddExternalLink,
    SearchSelection,
    Cut,
    Copy,
    Paste,
    PastePlain,
    SelectAll,
    CopyPath,
    RenameFile,
    MoveFile,
    OpenInDrive,
    RevealInNavigation,
}

#[derive(Clone)]
pub(super) struct DockResizeDrag;

#[derive(Clone)]
pub(super) struct SplitResizeDrag {
    pub(super) path: Vec<usize>,
    pub(super) before: usize,
}

#[derive(Clone)]
pub(super) struct WebCanvasDrag {
    pub(super) file: NodeId,
    pub(super) node_id: String,
    pub(super) last: Point<Pixels>,
    pub(super) scale: f64,
    pub(super) resize_handle: Option<tft_app::canvas_core::Handle>,
}

#[derive(Clone, Copy)]
pub(super) struct WebCanvasViewport {
    pub(super) zoom: f32,
    pub(super) pan: (f32, f32),
}

impl Default for WebCanvasViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

pub(super) struct WebCanvasCardEditor {
    pub(super) file: NodeId,
    pub(super) id: String,
    pub(super) editor: Entity<Editor>,
    pub(super) _subscription: Subscription,
}

#[derive(Clone)]
pub(super) struct WebFilePreview {
    pub(super) node: NodeId,
    pub(super) path: String,
    pub(super) anchor: Bounds<Pixels>,
    pub(super) offset: Option<usize>,
    pub(super) depth: usize,
}

pub(super) struct WebPreviewEditor {
    pub(super) editor: Entity<Editor>,
    pub(super) _subscription: Subscription,
}

pub(super) const WEB_PREVIEW_DEPTH_LIMIT: usize = 8;

pub(super) fn place_web_preview_caret(
    editor: gpui::WeakEntity<Editor>,
    position: Point<Pixels>,
    tries: usize,
    window: &mut Window,
) {
    window.on_next_frame(move |window, cx| {
        let placed = editor
            .update(cx, |editor, cx| editor.caret_at_point(position, window, cx))
            .unwrap_or(true);
        if !placed && tries > 0 {
            place_web_preview_caret(editor, position, tries - 1, window);
        }
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WebGraphSlider {
    Depth,
    TextFade,
    NodeSize,
    LinkSize,
    Center,
    Repel,
    Link,
    LinkDistance,
}

impl WebGraphSlider {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Depth => "Depth",
            Self::TextFade => "Text fade threshold",
            Self::NodeSize => "Node size",
            Self::LinkSize => "Link thickness",
            Self::Center => "Center force",
            Self::Repel => "Repel force",
            Self::Link => "Link force",
            Self::LinkDistance => "Link distance",
        }
    }

    pub(super) fn range(self) -> (f32, f32, f32) {
        match self {
            Self::Depth => (1.0, 5.0, 1.0),
            Self::TextFade => (-3.0, 3.0, 0.1),
            Self::NodeSize | Self::LinkSize => (0.1, 5.0, 0.1),
            Self::Center => (0.0, 1.0, 0.01),
            Self::Repel => (0.0, 20.0, 0.1),
            Self::Link => (0.0, 1.0, 0.01),
            Self::LinkDistance => (30.0, 500.0, 1.0),
        }
    }

    pub(super) fn value(
        self,
        config: &tft_formats::config::GraphConfig,
        local: WebLocalGraphOptions,
    ) -> f32 {
        let defaults = tft_app::graph_layout::Forces::default();
        match self {
            Self::Depth => local.jumps as f32,
            Self::TextFade => config.text_fade_multiplier.unwrap_or(0.0),
            Self::NodeSize => config.node_size_multiplier.unwrap_or(1.0),
            Self::LinkSize => config.line_size_multiplier.unwrap_or(1.0),
            Self::Center => config.center_strength.unwrap_or(defaults.center),
            Self::Repel => config.repel_strength.unwrap_or(defaults.repel),
            Self::Link => config.link_strength.unwrap_or(defaults.link),
            Self::LinkDistance => config.link_distance.unwrap_or(defaults.link_distance),
        }
    }

    pub(super) fn set(
        self,
        config: &mut tft_formats::config::GraphConfig,
        local: &mut WebLocalGraphOptions,
        value: f32,
    ) {
        if self == Self::Depth {
            local.jumps = value.round().clamp(1.0, 5.0) as u32;
            return;
        }
        let slot = match self {
            Self::Depth => unreachable!(),
            Self::TextFade => &mut config.text_fade_multiplier,
            Self::NodeSize => &mut config.node_size_multiplier,
            Self::LinkSize => &mut config.line_size_multiplier,
            Self::Center => &mut config.center_strength,
            Self::Repel => &mut config.repel_strength,
            Self::Link => &mut config.link_strength,
            Self::LinkDistance => &mut config.link_distance,
        };
        *slot = Some(value);
    }

    pub(super) fn value_at(self, fraction: f32) -> f32 {
        let (min, max, step) = self.range();
        let steps = ((min + fraction.clamp(0.0, 1.0) * (max - min) - min) / step).round();
        ((min + steps * step).clamp(min, max) * 100.0).round() / 100.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct WebLocalGraphOptions {
    pub(super) jumps: u32,
    pub(super) backlinks: bool,
    pub(super) forelinks: bool,
    pub(super) interlinks: bool,
}

impl Default for WebLocalGraphOptions {
    fn default() -> Self {
        Self {
            jumps: 1,
            backlinks: true,
            forelinks: true,
            interlinks: false,
        }
    }
}

pub(super) const WEB_GRAPH_GROUP_COLORS: &[u32] = &[
    0xe93147, 0xec7500, 0xe0ac00, 0x08b94e, 0x00bfbc, 0x086dff, 0x7852ee, 0xd53984,
];

pub(super) struct EmptyDragPreview;

#[derive(Clone)]
pub(super) struct TabReorderDrag {
    pub(super) source: tft_app::TabDragSource,
    pub(super) title: SharedString,
}

pub(super) struct TabDragPreview {
    pub(super) title: SharedString,
}

impl Render for EmptyDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl Render for TabDragPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        div()
            .px_3()
            .py_2()
            .rounded(px(4.))
            .bg(theme.tokens.tab_background_active)
            .text_color(theme.tokens.text_normal)
            .text_size(px(13.))
            .child(self.title.clone())
    }
}

/// Shared Files / tabs / Editor composition. The host supplies the initial
/// snapshot and owns persistence; this view updates the shared in-memory model.
pub(super) struct GroupViews {
    pub(super) editor: Entity<Editor>,
    pub(super) reading: Entity<ReadingView>,
    pub(super) pdf: Entity<PdfView>,
}

pub(super) struct WebTitleEdit {
    pub(super) group: u64,
    pub(super) path: String,
    pub(super) editing: tft_app::inline_field::Editing,
}

pub(super) struct WebTitleEditing {
    pub(super) focus: FocusHandle,
    pub(super) editing: Option<WebTitleEdit>,
    pub(super) layouts: HashMap<u64, tft_app::inline_field::Layout>,
}

pub(super) struct WebRadialTree {
    pub(super) view: Entity<RadialTree>,
    pub(super) _subscription: Subscription,
}

pub(super) static RADIAL_TREE_FONTS_REGISTERED: OnceLock<()> = OnceLock::new();
