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
use tft_app::file_tree::{FileTree, SortOrder};
use tft_app::pdf::view::PdfView;
use tft_app::reading::{
    self, EmbedSource, PropertyItemRemoved, ReadingEvent, ReadingView, TaskToggled,
};
use tft_app::text_input::{InputEvent, TextInput};
use tft_app::theme::Theme;
use tft_app::{
    BackendObjectId, FileMeta, FileOperationRequest, Layout, SidebarTab, NodeId, NodeKind,
    SplitDirection, Tab, TabGroup, VaultData, ViewMode, WorkspaceModel,
};
use tft_cache::LinkResolver;
#[cfg(feature = "browser-test")]
use tft_formats::files::VaultFile;

mod boot;
mod canvas;
mod commands;
mod sidebar;
mod document;
mod document_views;
mod drive;
mod embed_source;
mod focus;
mod graph;
mod graph_build;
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
mod search_index;
mod state;
mod sync;
mod title;
mod types;
mod vault;
mod vault_switcher;
mod view;

pub use commands::bind_keys;
use commands::{browser_keystrokes, RunWebCommand, WEB_COMMANDS};
use embed_source::*;
use graph_build::*;
use layout::*;
use search_index::*;
use types::*;

#[cfg(feature = "browser-test")]
#[derive(Clone)]
pub struct NoteDocument {
    pub path: String,
    pub contents: String,
}

pub struct WebWorkspace {
    graph_data: Arc<tft_graph::GraphData>,
    graph_layout: Arc<Mutex<tft_graph::Layout>>,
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
    /// Vault folder the graph is limited to; `None` is the whole vault.
    graph_scope: Option<String>,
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
    tree_selection: tft_app::file_tree::TreeSelection,
    tree_focus: FocusHandle,
    tree_focused_key: Option<String>,
    file_tree_context_menu: Option<FileTreeContextMenu>,
    tab_context_menu: Option<TabContextMenu>,
    editor_context_menu: Option<EditorContextMenu>,
    sidebar_width: f32,
    dock_dragging: bool,
    /// A narrow viewport shows the dock as an overlay instead of letting it
    /// squeeze the document.
    narrow_sidebar_open: bool,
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
