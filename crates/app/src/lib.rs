//! TFT application state and framework-independent shared services.

#[cfg(feature = "gpui-ui")]
pub use tft_document_ui::{editor, fold, gutter, math, mermaid, properties, render, rtl, suggest};
pub mod document_load;
pub mod editor_menu;
#[cfg(feature = "gpui-ui")]
pub mod editor_settings;
pub mod effect;
pub mod file_actions;
pub mod file_operation;
pub mod file_switcher;
pub mod file_tree_menu;
pub mod link;
#[cfg(feature = "gpui-ui")]
pub mod notices;
pub mod page_preview;
#[cfg(feature = "gpui-ui")]
pub mod prompt;
#[cfg(feature = "gpui-ui")]
pub mod prompts;
#[cfg(feature = "gpui-ui")]
pub mod quick_switcher;
pub mod save_queue;
pub mod save_session;
pub mod settings;
#[cfg(feature = "gpui-ui")]
pub mod settings_ui;
#[cfg(feature = "gpui-ui")]
pub mod suggestion_source;
pub mod tab_lifecycle;
pub mod tab_menu;
pub mod tree_keys;
#[cfg(feature = "gpui-ui")]
pub mod vault_state;
pub mod workspace;
#[cfg(feature = "gpui-ui")]
pub mod workspace_session;
#[cfg(feature = "gpui-ui")]
pub mod workspace_state;

pub use effect::VaultEffect;
pub use link::{
    resolve_internal_link, resolve_link_navigation, InternalLinkResolution, LinkNavigation,
};
#[cfg(feature = "gpui-ui")]
pub mod appearance;
pub use tft_domain::{
    BackendInstanceId, BackendObjectId, FileMeta, InvariantError, LookupError, NameConflict,
    NodeId, NodeKind, RenameError, ScannedNode, VaultData, VaultEvent, VaultNode,
};
pub use tft_workspace::{DocumentBinding, DocumentState, SortOrder, WriteOutcome};
pub use workspace::{
    current_history_entry_mut, cycle_tab_index, goto_tab_target, history_step,
    insert_tab_at_boundary, normalized_split_position, place_new_tab, plan_document_open,
    push_history_entry, rename_tab_paths, restore_closed_tab, split_dimensions_at, subpath_offset,
    tab_close_action_available, tab_close_action_keeps, tab_close_restorable, tab_focus,
    transfer_tab_between_strips, update_history_entry_state, ClosedTab, ClosedTabHistory,
    FileOperationRequest, HistoryDirection, HistoryEntry, Layout, PaneKind, PaneScope,
    RecentGroupOrder, SplitDirection, Tab, TabCloseAction, TabDragSource, TabFocus, TabGroup,
    TabTransferOutcome, WorkspaceModel, WorkspaceSidebarState, DEFAULT_SIDEBAR_WIDTH,
};

pub use tft_cache as cache;
pub use tft_highlight as highlight;
pub use tft_markdown as markdown;
#[cfg(feature = "math")]
pub use tft_math as math_core;
#[cfg(feature = "mermaid")]
pub use tft_mermaid as mermaid_core;
pub use tft_paste as paste;
pub use tft_search as search;
pub use tft_suggest as suggest_core;

pub mod file_tree;
pub mod remote;
pub mod search_results;
pub mod vault;
