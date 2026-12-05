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
pub(super) struct SidebarResizeDrag;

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
    pub(super) resize_handle: Option<tft_canvas::Handle>,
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
            .bg(theme.tokens.background_primary)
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
    pub(super) graph: Entity<GraphView>,
}

pub(super) struct WebTitleEdit {
    pub(super) group: u64,
    pub(super) path: String,
    pub(super) editing: tft_document_ui::inline_field::Editing,
}

pub(super) struct WebTitleEditing {
    pub(super) focus: FocusHandle,
    pub(super) editing: Option<WebTitleEdit>,
    pub(super) layouts: HashMap<u64, tft_document_ui::inline_field::Layout>,
}

pub(super) struct WebRadialTree {
    pub(super) view: Entity<RadialTree>,
    pub(super) _subscription: Subscription,
}

pub(super) static RADIAL_TREE_FONTS_REGISTERED: OnceLock<()> = OnceLock::new();
