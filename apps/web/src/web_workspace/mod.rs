//! A Web-hosted GPUI composition over TFT's shared vault and workspace models.
//! Storage and authentication are supplied by the host; editing stays in the
//! production Editor and document bytes live in `VaultData`.

use gpui::{
    canvas, div, fill, img, point, prelude::*, px, relative, size, Action, Animation, AnimationExt,
    App, Bounds, ClipboardItem, Context, DispatchPhase, DragMoveEvent, ElementInputHandler, Entity,
    EntityInputHandler, EventEmitter, FocusHandle, Focusable, FontWeight, HighlightStyle,
    HitboxBehavior, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, PathBuilder, Pixels, Point, Render, ScrollWheelEvent, SharedString,
    SharedUri, StyledText, Subscription, UTF16Selection, Window,
};
use radial_tree_explorer::{RadialTree, RadialTreeEvent, TreeViewOptions};
use std::cell::RefCell;
#[cfg(feature = "browser-test")]
use std::collections::BTreeSet;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tft_app::command_palette::{CommandPalette, PaletteEvent};
use tft_app::editor::Editor;
use tft_app::explorer::{FileTree, SortOrder};
use tft_app::pdf::view::PdfView;
use tft_app::reading::{
    self, EmbedSource, PropertyItemRemoved, ReadingEvent, ReadingView, TaskToggled,
};
use tft_app::text_input::{InputEvent, TextInput};
use tft_app::theme::Theme;
use tft_app::{
    BackendObjectId, FileMeta, FileOperationRequest, Layout, LeftTab, NodeId, NodeKind,
    SplitDirection, Tab, TabGroup, VaultData, ViewMode, WorkspaceModel,
};
use tft_cache::LinkResolver;
#[cfg(feature = "browser-test")]
use tft_formats::files::VaultFile;

mod boot;
mod canvas;
mod commands;
mod dock;
mod document;
mod document_views;
mod drive;
mod focus;
mod graph;
mod groups;
mod input;
mod layout;
mod links;
mod media;
mod menus;
mod previews;
mod quick_switcher;
mod render;
mod render_parts;
mod search;
mod state;
mod sync;
mod title;
mod vault;
mod vault_switcher;
mod view;

use layout::*;

#[derive(Debug, Clone, PartialEq, Action)]
#[action(namespace = web_workspace, no_json)]
struct RunWebCommand {
    id: String,
    binding: Option<String>,
}

const WEB_COMMANDS: &[&str] = &[
    "app:go-back",
    "app:go-forward",
    "app:toggle-left-sidebar",
    "editor:delete-paragraph",
    "editor:follow-link",
    "editor:insert-link",
    "editor:open-link-in-new-leaf",
    "editor:open-link-in-new-split",
    "editor:open-search",
    "editor:save-file",
    "editor:toggle-bold",
    "editor:toggle-checklist-status",
    "editor:toggle-comments",
    "editor:toggle-italics",
    "file-explorer:new-file",
    "global-search:open",
    "graph:open",
    "markdown:add-metadata-property",
    "markdown:toggle-preview",
    "switcher:open",
    "workspace:close",
    "workspace:edit-file-title",
    "workspace:goto-last-tab",
    "workspace:goto-tab-1",
    "workspace:goto-tab-2",
    "workspace:goto-tab-3",
    "workspace:goto-tab-4",
    "workspace:goto-tab-5",
    "workspace:goto-tab-6",
    "workspace:goto-tab-7",
    "workspace:goto-tab-8",
    "workspace:new-tab",
    "workspace:next-tab",
    "workspace:previous-tab",
];

fn browser_keystrokes(hotkey: &tft_app::formats::config::Hotkey) -> Vec<String> {
    let has_mod = hotkey.modifiers.iter().any(|modifier| modifier == "Mod");
    let variants = if has_mod {
        ["Meta", "Ctrl"]
            .into_iter()
            .map(|modifier| {
                let mut variant = hotkey.clone();
                for item in &mut variant.modifiers {
                    if item == "Mod" {
                        *item = modifier.into();
                    }
                }
                variant
            })
            .collect::<Vec<_>>()
    } else {
        vec![hotkey.clone()]
    };
    variants
        .iter()
        .filter_map(tft_app::commands::keystroke)
        .collect()
}

pub fn bind_keys(cx: &mut App) {
    let mut bindings = Vec::new();
    for (id, hotkeys) in tft_app::commands::default_hotkeys() {
        if !WEB_COMMANDS.contains(&id) || id == "app:toggle-left-sidebar" {
            // The dock toggle is handled by the root capture listener so it
            // works from an editor as well as the tree; binding it here would
            // toggle twice.
            continue;
        }
        for hotkey in hotkeys {
            for keys in browser_keystrokes(&hotkey) {
                bindings.push(KeyBinding::new(
                    &keys,
                    RunWebCommand {
                        id: id.into(),
                        binding: Some(keys.clone()),
                    },
                    None,
                ));
            }
        }
    }
    // The palette is a workspace accelerator rather than a registered command.
    for keys in ["cmd-shift-p", "ctrl-shift-p"] {
        bindings.push(KeyBinding::new(
            keys,
            RunWebCommand {
                id: "command-palette:open".into(),
                binding: None,
            },
            None,
        ));
    }
    cx.bind_keys(bindings);
    // Shortcuts that must work from any focused view: a global command
    // binding dispatches through the workspace even when the reading view
    // owns the keyboard.
    cx.bind_keys([
        KeyBinding::new(
            "cmd-\\",
            RunWebCommand {
                id: "web:toggle-dock".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "ctrl-\\",
            RunWebCommand {
                id: "web:toggle-dock".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "cmd-shift-r",
            RunWebCommand {
                id: "web:reload".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "ctrl-shift-r",
            RunWebCommand {
                id: "web:reload".into(),
                binding: None,
            },
            Some("Workspace"),
        ),
        KeyBinding::new(
            "cmd-\\",
            RunWebCommand {
                id: "web:toggle-dock".into(),
                binding: None,
            },
            Some("ReadingView"),
        ),
        KeyBinding::new(
            "ctrl-\\",
            RunWebCommand {
                id: "web:toggle-dock".into(),
                binding: None,
            },
            Some("ReadingView"),
        ),
    ]);
}

#[derive(Clone)]
struct SearchHit {
    node: NodeId,
    path: String,
    name: String,
    name_ranges: Vec<Range<usize>>,
    snippets: Vec<tft_search::MatchLine>,
    hits: Vec<Range<usize>>,
    contents: Arc<String>,
    match_count: usize,
    mtime: u64,
    ctime: u64,
}

struct SearchDocument {
    node: NodeId,
    path: String,
    contents: Arc<String>,
    metadata: tft_cache::CachedMetadata,
    mtime: u64,
    ctime: u64,
}

#[derive(Clone)]
struct QuickSwitcherHit {
    node: NodeId,
    path: String,
    label: String,
    alias: bool,
    ranges: Vec<Range<usize>>,
    downranked: bool,
}

#[derive(Clone)]
struct FileTreeContextMenu {
    position: Point<Pixels>,
    node: Option<NodeId>,
    key: String,
    path: String,
    is_folder: bool,
}

#[derive(Clone)]
struct TabContextMenu {
    position: Point<Pixels>,
    group: u64,
    index: usize,
}

#[derive(Clone)]
struct EditorContextMenu {
    group_id: u64,
    editor: bool,
    position: Point<Pixels>,
    selection: String,
    selected: bool,
    link: Option<reading::LinkTarget>,
    link_path: Option<String>,
    drive_id: Option<String>,
}

#[derive(Clone, Copy)]
enum EditorContextAction {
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
struct DockResizeDrag;

#[derive(Clone)]
struct SplitResizeDrag {
    path: Vec<usize>,
    before: usize,
}

#[derive(Clone)]
struct WebCanvasDrag {
    file: NodeId,
    node_id: String,
    last: Point<Pixels>,
    scale: f64,
    resize_handle: Option<tft_app::canvas_core::Handle>,
}

#[derive(Clone, Copy)]
struct WebCanvasViewport {
    zoom: f32,
    pan: (f32, f32),
}

impl Default for WebCanvasViewport {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: (0.0, 0.0),
        }
    }
}

struct WebCanvasCardEditor {
    file: NodeId,
    id: String,
    editor: Entity<Editor>,
    _subscription: Subscription,
}

#[derive(Clone)]
struct WebFilePreview {
    node: NodeId,
    path: String,
    anchor: Bounds<Pixels>,
    offset: Option<usize>,
    depth: usize,
}

struct WebPreviewEditor {
    editor: Entity<Editor>,
    _subscription: Subscription,
}

const WEB_PREVIEW_DEPTH_LIMIT: usize = 8;

fn place_web_preview_caret(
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
enum WebGraphSlider {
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
    fn label(self) -> &'static str {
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

    fn range(self) -> (f32, f32, f32) {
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

    fn value(self, config: &tft_formats::config::GraphConfig, local: WebLocalGraphOptions) -> f32 {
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

    fn set(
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

    fn value_at(self, fraction: f32) -> f32 {
        let (min, max, step) = self.range();
        let steps = ((min + fraction.clamp(0.0, 1.0) * (max - min) - min) / step).round();
        ((min + steps * step).clamp(min, max) * 100.0).round() / 100.0
    }
}

#[derive(Clone, Copy)]
struct WebLocalGraphOptions {
    jumps: u32,
    backlinks: bool,
    forelinks: bool,
    interlinks: bool,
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

const WEB_GRAPH_GROUP_COLORS: &[u32] = &[
    0xe93147, 0xec7500, 0xe0ac00, 0x08b94e, 0x00bfbc, 0x086dff, 0x7852ee, 0xd53984,
];

struct EmptyDragPreview;

#[derive(Clone)]
struct TabReorderDrag {
    source: tft_app::TabDragSource,
    title: SharedString,
}

struct TabDragPreview {
    title: SharedString,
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

#[cfg(feature = "browser-test")]
#[derive(Clone)]
pub struct NoteDocument {
    pub path: String,
    pub contents: String,
}

/// Shared Files / tabs / Editor composition. The host supplies the initial
/// snapshot and owns persistence; this view updates the shared in-memory model.
struct GroupViews {
    editor: Entity<Editor>,
    reading: Entity<ReadingView>,
    pdf: Entity<PdfView>,
}

struct WebTitleEdit {
    group: u64,
    path: String,
    editing: tft_app::inline_field::Editing,
}

struct WebTitleEditing {
    focus: FocusHandle,
    editing: Option<WebTitleEdit>,
    layouts: HashMap<u64, tft_app::inline_field::Layout>,
}

struct WebRadialTree {
    view: Entity<RadialTree>,
    _subscription: Subscription,
}

static RADIAL_TREE_FONTS_REGISTERED: OnceLock<()> = OnceLock::new();

pub struct WebWorkspace {
    graph_data: Arc<tft_app::graph_data::GraphData>,
    graph_layout: Arc<Mutex<tft_app::graph_layout::Layout>>,
    graph_config: tft_formats::config::GraphConfig,
    graph_previous_modes: HashMap<u64, (Option<NodeId>, Option<String>, ViewMode)>,
    radial_trees: HashMap<u64, WebRadialTree>,
    radial_tree_active: std::collections::HashSet<u64>,
    pending_radial_open: Option<(u64, String)>,
    graph_panel_open: bool,
    graph_search_input: Entity<TextInput>,
    graph_group_input: Entity<TextInput>,
    graph_editing_group: Option<usize>,
    graph_local_center: Option<String>,
    graph_local_options: WebLocalGraphOptions,
    graph_simulation_started: std::cell::Cell<bool>,
    graph_refresh_generation: u64,
    graph_scale: std::cell::Cell<f32>,
    graph_offset: std::cell::Cell<(f32, f32)>,
    graph_drag_start: std::cell::Cell<Option<Point<Pixels>>>,
    graph_drag_moved: std::cell::Cell<bool>,
    graph_hovered: std::cell::Cell<Option<usize>>,
    graph_slider_drag: std::cell::Cell<Option<WebGraphSlider>>,
    group_views: std::collections::HashMap<u64, GroupViews>,
    /// Live Preview widgets (tables, Mermaid, embeds) are built only when the
    /// Editor has an embed source, so every Web editor shares this snapshot.
    embed_source: Arc<WebEmbedSource>,
    title_editing: WebTitleEditing,
    command_palette: Entity<CommandPalette>,
    command_palette_open: bool,
    recent_commands: Vec<String>,
    file_preview_views: Vec<Entity<ReadingView>>,
    file_preview_pending: Option<WebFilePreview>,
    file_previews: Vec<Option<WebFilePreview>>,
    preview_editors: HashMap<usize, WebPreviewEditor>,
    file_preview_generation: u64,
    file_preview_hide_generation: u64,
    file_preview_pointer_over: Vec<bool>,
    hovered_preview_link: Option<(
        reading::LinkHover,
        String,
        tft_app::page_preview::Source,
        usize,
    )>,
    hovered_preview_file: Option<(WebFilePreview, bool)>,
    search_input: Entity<TextInput>,
    quick_switcher_input: Entity<TextInput>,
    quick_switcher_open: bool,
    quick_switcher_selected: usize,
    pending_quick_switcher_focus_restore: bool,
    pending_quick_switcher_open: Option<(NodeId, String)>,
    search_hits: Vec<SearchHit>,
    selected_search_hit: Option<usize>,
    selected_search_match: Option<(usize, usize)>,
    search_scroll_handles: RefCell<HashMap<Option<u64>, gpui::ScrollHandle>>,
    search_matching_case: bool,
    search_extra_context: bool,
    search_explain: bool,
    search_settings_open: bool,
    search_sort: SortOrder,
    search_sort_menu_open: bool,
    search_collapse_all: bool,
    search_toggled_paths: std::collections::HashSet<String>,
    pending_search_open: Option<(usize, Option<usize>)>,
    search_error: Option<String>,
    search_generation: u64,
    search_documents: Vec<SearchDocument>,
    /// Notes whose text has been requested but not streamed in yet.
    requested_text: std::collections::HashSet<NodeId>,
    /// Notes whose body actually came from the backend. A `refresh_reading`
    /// placeholder can put an empty string in `VaultData`, which must not be
    /// mistaken for loaded content.
    loaded_texts: std::collections::HashSet<NodeId>,
    /// Folders whose direct children have been fetched from Drive.
    loaded_folders: std::collections::HashSet<NodeId>,
    requested_folders: std::collections::HashSet<NodeId>,
    loading_folders: std::collections::HashSet<NodeId>,
    vault_menu_open: bool,
    recent_files: Vec<String>,
    excluded: tft_search::ExcludeFilters,
    switcher_config: tft_formats::config::SwitcherConfig,
    app_config: tft_formats::config::AppConfig,
    page_preview_config: tft_formats::config::PagePreviewConfig,
    hotkeys: tft_formats::config::Hotkeys,
    media_previews: HashMap<NodeId, String>,
    media_preview_loading: std::collections::HashSet<NodeId>,
    media_preview_errors: HashMap<NodeId, String>,
    canvas_scenes: HashMap<NodeId, tft_app::canvas_core::Scene>,
    canvas_origin: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    canvas_viewports: HashMap<NodeId, WebCanvasViewport>,
    canvas_background_drag: Option<(NodeId, Point<Pixels>)>,
    canvas_loading: std::collections::HashSet<NodeId>,
    canvas_errors: HashMap<NodeId, String>,
    canvas_saving: std::collections::HashSet<NodeId>,
    canvas_drag: Option<WebCanvasDrag>,
    canvas_card_editor: Option<WebCanvasCardEditor>,
    audio_ticking: std::collections::HashSet<NodeId>,
    pdf_loading: std::collections::HashSet<NodeId>,
    pdf_loaded: std::collections::HashSet<NodeId>,
    pdf_errors: HashMap<NodeId, String>,
    vault: VaultData,
    tree: FileTree,
    tree_selection: tft_app::explorer::TreeSelection,
    tree_focus: FocusHandle,
    tree_focused_key: Option<String>,
    file_tree_context_menu: Option<FileTreeContextMenu>,
    tab_context_menu: Option<TabContextMenu>,
    editor_context_menu: Option<EditorContextMenu>,
    dock_width: f32,
    dock_dragging: bool,
    /// A narrow viewport shows the dock as an overlay instead of letting it
    /// squeeze the document.
    narrow_dock_open: bool,
    /// The last painted viewport was narrow, so opening a file closes the drawer.
    narrow_viewport: bool,
    tab_drop_boundary: Option<usize>,
    tab_drop_zone: Option<(u64, tft_app::ui::WorkspaceDropZone)>,
    split_dragging: Option<(Vec<usize>, usize)>,
    model: WorkspaceModel,
    closed_tab_history: tft_app::workspace::ClosedTabHistory,
    vault_name: String,
    drive_controls: bool,
    pending_link: Option<(reading::LinkTarget, bool)>,
    pending_link_source: Option<String>,
    last_link_event: String,
    recent_group_order: Vec<u64>,
    /// Last workspace action dispatched to the root handler; Web is a good
    /// place to lose key focus, so this makes dispatch testable.
    last_web_action: String,
    group_subscriptions: std::collections::HashMap<u64, Vec<Subscription>>,
    _subscriptions: Vec<Subscription>,
}

pub enum WebWorkspaceEvent {
    Edited {
        node: NodeId,
        contents: String,
    },
    WorkspaceStateChanged(String),
    FileOperationRequested(FileOperationRequest),
    CreateCanvasRequested {
        parent: String,
    },
    CreateFileFromLink {
        parent: String,
        name: String,
        kind: tft_formats::FileKind,
    },
    CanvasEdgeLabelRequested {
        file: NodeId,
        edge_id: String,
        label: String,
    },
    SaveRequested,
    SwitchVaultRequested,
    NoteTextRequested {
        node: NodeId,
        path: String,
    },
    FolderChildrenRequested {
        node: NodeId,
        path: String,
    },
    ChooseVaultRequested,
    RenameFileRequested {
        from: String,
        to: String,
    },
    RenameFilePromptRequested {
        path: String,
    },
    MoveFilePromptRequested {
        path: String,
    },
    RenameHeadingRequested {
        path: String,
        line: u32,
        initial: String,
    },
    DuplicateFileRequested {
        path: String,
    },
    DeleteFileRequested {
        path: String,
    },
}

impl EventEmitter<WebWorkspaceEvent> for WebWorkspace {}

fn document_text(vault: &VaultData, node: NodeId) -> String {
    vault
        .text(node)
        .map(|text| text.as_ref().clone())
        .unwrap_or_default()
}


fn build_search_index(vault: &VaultData) -> Vec<SearchDocument> {
    let mut documents = vault
        .files()
        .iter()
        .filter(|file| file.kind == tft_formats::FileKind::Markdown)
        .filter_map(|file| {
            let node = vault.lookup(&file.path).ok()?;
            let contents = vault.text(node)?.clone();
            let metadata = tft_cache::index_markdown(&contents);
            Some(SearchDocument {
                node,
                path: file.path.clone(),
                contents,
                metadata,
                mtime: file.mtime,
                ctime: file.ctime,
            })
        })
        .collect::<Vec<_>>();
    documents.sort_by(|a, b| tft_search::natural_cmp(&a.path, &b.path));
    documents
}

fn sort_web_search_hits(hits: &mut [SearchHit], order: SortOrder) {
    hits.sort_by(|a, b| {
        tft_app::search_results::compare_search_results(
            tft_app::search_results::SearchSortKey {
                name: &a.name,
                path: &a.path,
                modified: a.mtime,
                created: a.ctime,
            },
            tft_app::search_results::SearchSortKey {
                name: &b.name,
                path: &b.path,
                modified: b.mtime,
                created: b.ctime,
            },
            order,
        )
    });
}

fn build_web_graph(
    vault: &VaultData,
    documents: &[SearchDocument],
    excluded: &tft_search::ExcludeFilters,
    config: &tft_formats::config::GraphConfig,
    local: Option<&str>,
    local_options: WebLocalGraphOptions,
) -> (
    tft_app::graph_data::GraphData,
    tft_app::graph_layout::Layout,
) {
    let cache = tft_cache::MetadataCache::new(
        vault_resolver(vault),
        documents
            .iter()
            .map(|document| (document.path.clone(), document.metadata.clone())),
    );
    let data = tft_app::graph_data::build_graph(
        vault,
        &cache,
        excluded,
        config,
        local,
        tft_app::graph_data::LocalGraphOptions {
            jumps: local_options.jumps,
            backlinks: local_options.backlinks,
            forelinks: local_options.forelinks,
            interlinks: local_options.interlinks,
        },
    );
    let defaults = tft_app::graph_layout::Forces::default();
    let mut layout = tft_app::graph_layout::Layout::new(
        data.nodes.len(),
        data.edges.clone(),
        tft_app::graph_layout::Forces {
            center: config.center_strength.unwrap_or(defaults.center),
            repel: config.repel_strength.unwrap_or(defaults.repel),
            link: config.link_strength.unwrap_or(defaults.link),
            link_distance: config.link_distance.unwrap_or(defaults.link_distance),
        },
    );
    for (body, node) in layout.bodies.iter_mut().zip(&data.nodes) {
        body.mass = 1.0 + (node.degree as f32).sqrt() * 0.5;
    }
    (data, layout)
}

fn graph_screen_positions(
    bodies: &[tft_app::graph_layout::Body],
    bounds: Bounds<Pixels>,
    zoom: f32,
    offset: (f32, f32),
) -> Vec<Point<Pixels>> {
    if bodies.is_empty() {
        return Vec::new();
    }
    let (min_x, max_x, min_y, max_y) = bodies.iter().fold(
        (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ),
        |(min_x, max_x, min_y, max_y), body| {
            (
                min_x.min(body.x),
                max_x.max(body.x),
                min_y.min(body.y),
                max_y.max(body.y),
            )
        },
    );
    let span = (max_x - min_x).max(max_y - min_y).max(1.0);
    let fit = (bounds.size.width.as_f32().min(bounds.size.height.as_f32()) * 0.82 / span)
        .clamp(0.01, 8.0)
        * zoom;
    let center_x = (min_x + max_x) * 0.5;
    let center_y = (min_y + max_y) * 0.5;
    let center = bounds.center();
    bodies
        .iter()
        .map(|body| {
            point(
                center.x + px((body.x - center_x) * fit + offset.0),
                center.y + px((body.y - center_y) * fit + offset.1),
            )
        })
        .collect()
}

struct VaultEmbedSource<'a> {
    vault: &'a VaultData,
    resolver: LinkResolver,
}

impl<'a> VaultEmbedSource<'a> {
    fn new(vault: &'a VaultData) -> Self {
        Self {
            vault,
            resolver: vault_resolver(vault),
        }
    }
}

impl EmbedSource for VaultEmbedSource<'_> {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String> {
        self.resolver
            .resolve(linktext, source_path)
            .map(str::to_owned)
    }

    fn read(&self, path: &str) -> Option<String> {
        let node = self.vault.lookup(path).ok()?;
        self.vault.text(node).map(|text| text.as_ref().clone())
    }

    fn absolute(&self, path: &str) -> PathBuf {
        PathBuf::from(path)
    }
}

/// An owned Live Preview embed source over a Vault snapshot. Editors build
/// widgets (tables, Mermaid, embeds) on a background thread and cannot borrow
/// `WebWorkspace`'s vault, so the host refreshes this snapshot when the vault
/// gains files or text.
struct WebEmbedSource {
    snapshot: Mutex<WebEmbedSnapshot>,
}

struct WebEmbedSnapshot {
    resolver: LinkResolver,
    texts: HashMap<String, Arc<String>>,
}

impl WebEmbedSource {
    fn new(vault: &VaultData) -> Self {
        Self {
            snapshot: Mutex::new(WebEmbedSnapshot::from_vault(vault)),
        }
    }

    fn refresh(&self, vault: &VaultData) {
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = WebEmbedSnapshot::from_vault(vault);
        }
    }
}

impl WebEmbedSnapshot {
    fn from_vault(vault: &VaultData) -> Self {
        Self {
            resolver: vault_resolver(vault),
            texts: vault
                .file_ids()
                .into_iter()
                .filter_map(|(node, file)| vault.text(node).map(|text| (file.path, text.clone())))
                .collect(),
        }
    }
}

impl EmbedSource for WebEmbedSource {
    fn resolve(&self, linktext: &str, source_path: &str) -> Option<String> {
        let snapshot = self.snapshot.lock().ok()?;
        snapshot
            .resolver
            .resolve(linktext, source_path)
            .map(str::to_owned)
    }

    fn read(&self, path: &str) -> Option<String> {
        let snapshot = self.snapshot.lock().ok()?;
        snapshot.texts.get(path).map(|text| text.as_ref().clone())
    }

    fn absolute(&self, path: &str) -> PathBuf {
        PathBuf::from(path)
    }
}
