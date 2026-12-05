//! TFT application state and framework-independent shared services.

#[cfg(feature = "gpui-ui")]
pub use tft_document_ui::{
    document_state, editor, fixed, fold, gutter, inline_field, math, mermaid, preview, properties,
    reading, rtl, suggest, title_field,
};
#[cfg(feature = "gpui-ui")]
pub use tft_shared_ui::{assets, design, keymap, text_input, theme, ui};
pub mod effect;
pub mod file_switcher;
pub mod file_tree_menu;
pub mod link;
pub mod page_preview;
#[cfg(feature = "gpui-ui")]
pub mod prompt;
#[cfg(feature = "gpui-ui")]
pub mod suggestion_source;
#[cfg(feature = "gpui-ui")]
pub mod vault_state;
pub mod workspace;

pub use effect::VaultEffect;
pub use link::{
    resolve_internal_link, resolve_link_navigation, InternalLinkResolution, LinkNavigation,
};
#[cfg(feature = "gpui-ui")]
pub use tft_document_ui::DocumentState;
#[cfg(feature = "gpui-ui")]
pub mod appearance;
pub use tft_domain::{
    BackendInstanceId, BackendObjectId, FileMeta, InvariantError, LookupError, NameConflict,
    NodeId, NodeKind, RenameError, ScannedNode, VaultData, VaultEvent, VaultNode,
};
pub use tft_workspace::{DocumentBinding, SortOrder};
pub use workspace::{
    current_history_entry_mut, cycle_tab_index, history_step, insert_tab_at_boundary,
    normalized_split_position, place_new_tab, push_history_entry, selection_step,
    split_dimensions_at, subpath_offset, tab_close_action_available, tab_close_action_keeps,
    transfer_tab_between_strips, update_history_entry_state, ClosedTabHistory,
    FileOperationRequest, HistoryDirection, HistoryEntry, Layout, PaneKind, PaneScope, SidebarTab,
    SplitDirection, Tab, TabCloseAction, TabDragSource, TabGroup, TabTransferOutcome,
    WorkspaceModel, WorkspaceSidebarState,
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
