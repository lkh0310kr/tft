//! A Web-hosted GPUI composition over TFT's shared vault and workspace models.
//! Storage and authentication are supplied by the host; editing stays in the
//! production Editor and document bytes live in `VaultData`.

use gpui::{
    canvas, div, img, point, prelude::*, px, relative, Action, Animation, AnimationExt, App,
    Bounds, ClipboardItem, Context, DragMoveEvent, Entity, EventEmitter, FocusHandle, Focusable,
    HighlightStyle, HitboxBehavior, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, ObjectFit, PathBuilder, Pixels, Point, Render, ScrollWheelEvent, SharedString,
    SharedUri, StyledText, Subscription, Window,
};
use std::cell::RefCell;
#[cfg(feature = "browser-test")]
use std::collections::BTreeSet;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::Duration;
use tft_app::{
    BackendObjectId, FileMeta, FileOperationRequest, Layout, NodeId, NodeKind, PaneKind,
    RecentGroupOrder, SortOrder, SplitDirection, Tab, TabGroup, VaultData, WorkspaceModel,
};
use tft_cache::LinkResolver;
use tft_canvas_plugin::tft_canvas;
use tft_document_ui::editor::Editor;
use tft_document_ui::render as document_render;
use tft_document_ui::render::{DocumentEvent, DocumentView, EmbedSource};
use tft_file_tree::FileTree;
#[cfg(feature = "browser-test")]
use tft_formats::files::VaultFile;
use tft_graph_plugin::{GraphEvent, GraphView};
use tft_pdf_plugin::PdfView;
use tft_radial_tree_plugin::{RadialTree, RadialTreeEvent, TreeViewOptions};
use tft_shared_ui::component::text_input::{InputEvent, TextInput};
use tft_shared_ui::foundation::theme::Theme;

#[path = "boot.rs"]
mod boot;
#[path = "canvas.rs"]
mod canvas;
#[path = "commands.rs"]
mod commands;
#[path = "document.rs"]
mod document;
#[path = "document_views.rs"]
mod document_views;
#[path = "drive.rs"]
mod drive;
#[path = "embed_source.rs"]
mod embed_source;
#[path = "focus.rs"]
mod focus;
#[path = "graph.rs"]
mod graph;
#[path = "groups.rs"]
mod groups;
#[path = "input.rs"]
mod input;
#[path = "layout.rs"]
mod layout;
#[path = "links.rs"]
mod links;
#[path = "media.rs"]
mod media;
#[path = "menus.rs"]
mod menus;
#[path = "notices.rs"]
mod notices;
#[path = "plugins.rs"]
mod plugins;
#[path = "previews.rs"]
mod previews;
#[path = "quick_switcher.rs"]
mod quick_switcher;
#[path = "render.rs"]
mod render;
#[path = "render_parts.rs"]
mod render_parts;
#[path = "search.rs"]
mod search;
#[path = "settings.rs"]
mod settings;
#[path = "search_index.rs"]
mod search_index;
#[path = "sidebar.rs"]
mod sidebar;
#[path = "state.rs"]
mod state;
#[path = "sync.rs"]
mod sync;
#[path = "title.rs"]
mod title;
#[path = "types.rs"]
mod types;
#[path = "vault.rs"]
mod vault;
#[path = "vault_switcher.rs"]
mod vault_switcher;
#[path = "view.rs"]
mod view;

pub use commands::bind_keys;
use commands::{browser_keystrokes, RunWebCommand};
use embed_source::*;
use layout::*;
pub use plugins::bind_plugin_keys;
use search_index::*;
use types::*;

#[cfg(feature = "browser-test")]
#[derive(Clone)]
pub struct NoteDocument {
    pub path: String,
    pub contents: String,
}

pub struct WebWorkspace {
    radial_trees: HashMap<u64, WebRadialTree>,
    radial_tree_active: HashSet<u64>,
    pending_radial_open: Option<(u64, String)>,
    graph_refresh_generation: u64,
    group_views: HashMap<u64, GroupViews>,
    /// the Editor widgets (tables, Mermaid, embeds) are built only when the
    /// Editor has an embed source, so every Web editor shares this snapshot.
    embed_source: Arc<WebEmbedSource>,
    title_editing: WebTitleEditing,
    file_preview_views: Vec<Entity<DocumentView>>,
    file_preview_pending: Option<WebFilePreview>,
    file_previews: Vec<Option<WebFilePreview>>,
    preview_editors: HashMap<usize, WebPreviewEditor>,
    file_preview_generation: u64,
    file_preview_hide_generation: u64,
    file_preview_pointer_over: Vec<bool>,
    hovered_preview_link: Option<(
        document_render::LinkHover,
        String,
        tft_app::page_preview::Source,
        usize,
    )>,
    hovered_preview_file: Option<(WebFilePreview, bool)>,
    search_input: Entity<TextInput>,
    switcher: Entity<tft_app::quick_switcher::QuickSwitcher>,
    quick_switcher_open: bool,
    pending_quick_switcher_focus_restore: bool,
    pending_quick_switcher_open: Option<(NodeId, String)>,
    search_hits: Vec<SearchHit>,
    selected_search_hit: Option<usize>,
    selected_search_match: Option<(usize, usize)>,
    search_scroll_handles: RefCell<HashMap<Option<u64>, gpui::ScrollHandle>>,
    search_matching_case: bool,
    search_settings_open: bool,
    search_sort: SortOrder,
    search_sort_menu_open: bool,
    search_collapse_all: bool,
    search_toggled_paths: HashSet<String>,
    pending_search_open: Option<(usize, Option<usize>)>,
    search_error: Option<String>,
    search_generation: u64,
    search_documents: Vec<SearchDocument>,
    /// Notes whose text has been requested but not streamed in yet.
    requested_text: HashSet<NodeId>,
    /// Notes whose body actually came from the backend.
    /// placeholder can put an empty string in `VaultData`, which must not be
    /// mistaken for loaded content.
    loaded_texts: HashSet<NodeId>,
    /// Folders whose direct children have been fetched from Drive.
    loaded_folders: HashSet<NodeId>,
    requested_folders: HashSet<NodeId>,
    loading_folders: HashSet<NodeId>,
    vault_menu_open: bool,
    recent_files: Vec<String>,
    excluded: tft_search::ExcludeFilters,
    switcher_config: tft_formats::config::SwitcherConfig,
    appearance: tft_formats::config::AppearanceConfig,
    app_config: tft_formats::config::AppConfig,
    page_preview_config: tft_formats::config::PagePreviewConfig,
    hotkeys: tft_formats::config::Hotkeys,
    media_previews: HashMap<NodeId, String>,
    media_preview_loading: HashSet<NodeId>,
    media_preview_errors: HashMap<NodeId, String>,
    canvas_scenes: HashMap<NodeId, tft_canvas::Scene>,
    canvas_origin: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    canvas_viewports: HashMap<NodeId, WebCanvasViewport>,
    canvas_background_drag: Option<(NodeId, Point<Pixels>)>,
    canvas_loading: HashSet<NodeId>,
    canvas_errors: HashMap<NodeId, String>,
    canvas_saving: HashSet<NodeId>,
    canvas_drag: Option<WebCanvasDrag>,
    canvas_card_editor: Option<WebCanvasCardEditor>,
    audio_ticking: HashSet<NodeId>,
    pdf_loading: HashSet<NodeId>,
    pdf_loaded: HashSet<NodeId>,
    pdf_errors: HashMap<NodeId, String>,
    vault: VaultData,
    tree: FileTree,
    tree_selection: tft_file_tree::TreeSelection,
    tree_focus: FocusHandle,
    tree_focused_key: Option<String>,
    file_tree_context_menu: Option<FileTreeContextMenu>,
    tab_context_menu: Option<TabContextMenu>,
    editor_context_menu: Option<EditorContextMenu>,
    dock_dragging: bool,
    tab_drop_boundary: Option<usize>,
    tab_drop_zone: Option<(u64, tft_shared_ui::specific::workspace::WorkspaceDropZone)>,
    split_dragging: Option<(Vec<usize>, usize)>,
    model: WorkspaceModel,
    closed_tab_history: tft_app::workspace::ClosedTabHistory,
    vault_name: String,
    drive_controls: bool,
    pending_link: Option<(document_render::LinkTarget, bool)>,
    pending_link_source: Option<String>,
    #[cfg_attr(not(feature = "browser-test"), allow(dead_code))]
    last_link_event: String,
    recent_group_order: RecentGroupOrder,
    /// Stable status and transient notices, shared with Desktop.
    feedback: tft_app::notices::FeedbackState,
    settings_open: bool,
    /// Last workspace action dispatched to the root handler; Web is a good
    /// place to lose key focus, so this makes dispatch testable.
    last_web_action: String,
    group_subscriptions: HashMap<u64, Vec<Subscription>>,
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
    CreateGraphRequested {
        parent: String,
    },
    GraphConfigChanged {
        node: NodeId,
        contents: String,
    },
    PagePreviewConfigChanged(tft_formats::config::PagePreviewConfig),
    AppearanceConfigChanged(tft_formats::config::AppearanceConfig),
    AppConfigChanged(tft_formats::config::AppConfig),
    CreateLinkPathRequested {
        path: String,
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
