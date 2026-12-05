//! Workspace application state shared by Desktop and Web. No UI or I/O.

use crate::NodeId;
use serde_json::{json, Map, Value};

/// A platform-neutral request from the Workspace UI to its host. The parent
/// is a Vault-relative path (`""` means the Vault root); filesystem paths and
/// remote object IDs stay inside the platform adapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOperationRequest {
    CreateNote { parent: String },
    CreateFolder { parent: String },
}

pub use tft_plugin_api::{PaneKind, PaneScope};

/// Pane limit used by workspace split controls and command availability.
pub const MAX_WORKSPACE_GROUPS: usize = 8;

pub fn workspace_can_split(group_count: usize) -> bool {
    group_count < MAX_WORKSPACE_GROUPS
}

/// The filename shown in a workspace tab. Markdown names use the Explorer's
/// normal display rule; canvas, PDF, audio, and video names omit their known
/// format extension as the native workspace does.
pub fn tab_display_name(file_name: &str) -> &str {
    match file_name.rsplit_once('.') {
        Some((stem, ext))
            if (ext.eq_ignore_ascii_case("canvas")
                || ext.eq_ignore_ascii_case("graph")
                || ext.eq_ignore_ascii_case("radial-tree")
                || ext.eq_ignore_ascii_case("pdf")
                || matches!(
                    tft_formats::FileKind::from_extension(&ext.to_ascii_lowercase()),
                    tft_formats::FileKind::Audio | tft_formats::FileKind::Video
                ))
                && !stem.is_empty() =>
        {
            stem
        }
        _ => crate::file_tree::display_name(file_name),
    }
}

/// The title shared by a workspace tab and its view header.
pub fn workspace_leaf_title(path: Option<&str>, untitled: &str) -> String {
    match path {
        Some(path) => tab_display_name(path.rsplit('/').next().unwrap_or(path)).to_owned(),
        None => untitled.to_owned(),
    }
}

/// Folder breadcrumbs for a vault-relative file path. Each pair contains the
/// displayed folder name and its vault-relative path, ready for a host to bind
/// to its own navigation action.
pub fn workspace_breadcrumbs(path: Option<&str>) -> Vec<(String, String)> {
    let Some(directory) =
        path.and_then(|path| path.rsplit_once('/').map(|(directory, _)| directory))
    else {
        return Vec::new();
    };

    let mut accumulated = String::new();
    directory
        .split('/')
        .filter(|part| !part.is_empty())
        .map(|part| {
            if !accumulated.is_empty() {
                accumulated.push('/');
            }
            accumulated.push_str(part);
            (part.to_owned(), accumulated.clone())
        })
        .collect()
}

/// Opening a linked note from a special pane or a pinned tab uses a fresh tab.
/// An explicit new-tab request always takes precedence; reopening the current
/// pinned note stays in place, matching the Desktop workspace rule.
pub fn linked_note_opens_new_tab(
    opens_links_new_tab: bool,
    active_tab_pinned: bool,
    active_path: Option<&str>,
    target_path: &str,
    explicitly_new_tab: bool,
) -> bool {
    explicitly_new_tab
        || opens_links_new_tab
        || (active_tab_pinned && active_path != Some(target_path))
}

/// Resolves a wikilink heading or block subpath to the start offset shared by
/// Desktop and Web. Heading comparison uses the same Markdown parser as the
/// editor and strips inline markup before matching.
pub fn subpath_offset(
    metadata: &tft_cache::CachedMetadata,
    subpath: &tft_markdown::Subpath<'_>,
) -> Option<usize> {
    match subpath {
        tft_markdown::Subpath::Headings(names) => {
            let last = names.last()?;
            metadata
                .headings
                .iter()
                .find(|heading| {
                    let parsed = tft_markdown::parse(&heading.heading);
                    let text = match parsed.blocks.first().map(|block| &block.kind) {
                        Some(tft_markdown::BlockKind::Paragraph { content }) => {
                            tft_markdown::plain_text(content)
                        }
                        _ => heading.heading.clone(),
                    };
                    text.trim().eq_ignore_ascii_case(last.trim())
                })
                .map(|heading| heading.position.start.offset)
        }
        tft_markdown::Subpath::Block(id) => metadata
            .blocks
            .get(&id.to_lowercase())
            .or_else(|| metadata.blocks.get(*id))
            .map(|block| block.position.start.offset),
    }
}

pub const DEFAULT_SIDEBAR_WIDTH: f32 = 300.0;

/// Platform-neutral state and transitions for the workspace's left dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorkspaceSidebarState {
    pub visible: bool,
    pub width: f32,
}

impl Default for WorkspaceSidebarState {
    fn default() -> Self {
        Self {
            visible: true,
            width: DEFAULT_SIDEBAR_WIDTH,
        }
    }
}

impl WorkspaceSidebarState {
    pub fn set_visible(&mut self, visible: bool) {
        self.visible = visible;
    }

    pub fn toggle(&mut self) -> bool {
        self.visible = !self.visible;
        self.visible
    }

    pub fn show(&mut self) {
        self.visible = true;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HistoryEntry {
    pub node: Option<NodeId>,
    pub path: String,
    pub mode: PaneKind,
    pub offset: usize,
}

impl HistoryEntry {
    pub fn new(path: String, mode: PaneKind) -> Self {
        Self {
            node: None,
            path,
            mode,
            offset: 0,
        }
    }

    pub fn with_node(node: NodeId, path: String, mode: PaneKind, offset: usize) -> Self {
        Self {
            node: Some(node),
            path,
            mode,
            offset,
        }
    }
}

/// Moves a one-based history cursor in the requested direction.
/// Returns the new cursor, or `None` when the cursor cannot move.
pub fn history_step(
    history_ix: usize,
    history_len: usize,
    direction: HistoryDirection,
) -> Option<usize> {
    match direction {
        HistoryDirection::Forward => history_ix
            .checked_add(1)
            .filter(|next| *next <= history_len),
        HistoryDirection::Back => history_ix.checked_sub(1).filter(|previous| *previous >= 1),
    }
}

/// Drops the forward branch and appends a new current history entry.
pub fn push_history_entry(
    history: &mut Vec<HistoryEntry>,
    history_ix: &mut usize,
    entry: HistoryEntry,
) {
    history.truncate(*history_ix);
    history.push(entry);
    *history_ix = history.len();
}

/// Returns the current history entry for the one-based cursor used by tabs.
pub fn current_history_entry_mut(
    history: &mut [HistoryEntry],
    history_ix: usize,
) -> Option<&mut HistoryEntry> {
    history.get_mut(history_ix.checked_sub(1)?)
}

/// Updates the visible view state only when the history cursor still points at
/// the expected note. Hosts use this when saving a caret or reading position
/// before switching modes or navigating elsewhere.
pub fn update_history_entry_state(
    history: &mut [HistoryEntry],
    history_ix: usize,
    expected_path: &str,
    mode: PaneKind,
    offset: usize,
) -> bool {
    let Some(entry) = current_history_entry_mut(history, history_ix) else {
        return false;
    };
    if entry.path != expected_path {
        return false;
    }
    entry.mode = mode;
    entry.offset = offset;
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryDirection {
    Back,
    Forward,
}

#[derive(Debug, Clone)]
pub struct Tab {
    /// Runtime identity for per-tab pane instances. Not persisted.
    pub id: u64,
    pub node: Option<NodeId>,
    pub path: Option<String>,
    pub mode: PaneKind,
    pub history: Vec<HistoryEntry>,
    pub history_ix: usize,
    pub leaf: Option<Value>,
    pub view_state: Option<Value>,
    pub pinned: bool,
}

/// A tab removed from a strip, with the index it occupied so closing can be
/// undone in place.
#[derive(Debug, Clone, PartialEq)]
pub struct ClosedTab {
    pub index: usize,
    pub tab: Tab,
}

/// What [`TabGroup::close_tabs_keeping`] closed and whether the previously
/// active tab is still the active one.
pub struct CloseTabsOutcome {
    pub closed: Vec<ClosedTab>,
    pub kept_active: bool,
}

/// Session-local history for recently closed tabs. Hosts decide whether a
/// special tab is restorable; the shared history owns ordering and retention.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ClosedTabHistory {
    tabs: Vec<(usize, Tab)>,
}

impl ClosedTabHistory {
    pub const LIMIT: usize = 20;

    pub fn remember(&mut self, index: usize, tab: Tab, restorable: bool) {
        if !restorable {
            return;
        }
        self.tabs.push((index, tab));
        if self.tabs.len() > Self::LIMIT {
            self.tabs.remove(0);
        }
    }

    /// Remembers a closed tab using the shared restorable rule; `tool`
    /// says whether its pane kind is a tool surface.
    pub fn remember_tab(&mut self, index: usize, tab: Tab, tool: bool) {
        let restorable = tab_close_restorable(&tab, tool);
        self.remember(index, tab, restorable);
    }

    pub fn take_last(&mut self) -> Option<(usize, Tab)> {
        self.tabs.pop()
    }

    pub fn clear(&mut self) {
        self.tabs.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }
}

/// Which view takes the keyboard for a tab. The host turns this into its own
/// focus handle; an editor and a tool view do not share one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabFocus {
    Editor,
    View(PaneKind),
}

pub fn tab_focus(tab: &Tab) -> TabFocus {
    match tab.mode {
        PaneKind::EDITOR | PaneKind::EMPTY => TabFocus::Editor,
        mode => TabFocus::View(mode),
    }
}

/// Platform-neutral identity of a tab being dragged. Each host adds its own
/// visual preview and computes drop geometry in its native coordinate space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabDragSource {
    pub group_id: u64,
    pub tab_index: usize,
}

pub fn next_tab_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl PartialEq for Tab {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node
            && self.path == other.path
            && self.mode == other.mode
            && self.history == other.history
            && self.history_ix == other.history_ix
            && self.leaf == other.leaf
            && self.view_state == other.view_state
            && self.pinned == other.pinned
    }
}

impl Tab {
    pub fn empty(mode: PaneKind) -> Self {
        Self {
            id: next_tab_id(),
            node: None,
            path: None,
            mode,
            history: Vec::new(),
            history_ix: 0,
            leaf: None,
            view_state: None,
            pinned: false,
        }
    }

    pub fn unloaded(path: String, mode: PaneKind) -> Self {
        Self {
            history: vec![HistoryEntry::new(path.clone(), mode)],
            history_ix: 1,
            path: Some(path),
            ..Self::empty(mode)
        }
    }

    pub fn open(&mut self, path: String, mode: PaneKind, offset: usize) {
        self.open_target(None, path, mode, offset);
    }

    pub fn open_node(&mut self, node: NodeId, path: String, mode: PaneKind, offset: usize) {
        self.open_target(Some(node), path, mode, offset);
    }

    /// Binds the tab and its current history entry to the node a host
    /// resolved for its path. Splits copy the tab without a node so each host
    /// can resolve it against its own vault.
    pub fn bind_node(&mut self, node: NodeId) {
        self.node = Some(node);
        if let Some(entry) = current_history_entry_mut(&mut self.history, self.history_ix) {
            entry.node = Some(node);
        }
    }

    fn open_target(&mut self, node: Option<NodeId>, path: String, mode: PaneKind, offset: usize) {
        if self.node == node && self.path.as_deref() == Some(path.as_str()) {
            self.mode = mode;
            if let Some(entry) = current_history_entry_mut(&mut self.history, self.history_ix) {
                entry.offset = offset;
                entry.mode = mode;
            }
            return;
        }
        push_history_entry(
            &mut self.history,
            &mut self.history_ix,
            HistoryEntry {
                node,
                path: path.clone(),
                mode,
                offset,
            },
        );
        self.node = node;
        self.path = Some(path);
        self.mode = mode;
    }

    pub fn back(&mut self) -> Option<&HistoryEntry> {
        self.history_ix =
            history_step(self.history_ix, self.history.len(), HistoryDirection::Back)?;
        let entry = self.history.get(self.history_ix - 1)?;
        self.node = entry.node;
        self.path = Some(entry.path.clone());
        self.mode = entry.mode;
        Some(entry)
    }

    pub fn forward(&mut self) -> Option<&HistoryEntry> {
        self.history_ix = history_step(
            self.history_ix,
            self.history.len(),
            HistoryDirection::Forward,
        )?;
        let entry = self.history.get(self.history_ix - 1)?;
        self.node = entry.node;
        self.path = Some(entry.path.clone());
        self.mode = entry.mode;
        Some(entry)
    }
}

/// A fresh tab on `path`: no history or view state, so back/forward start
/// empty on both hosts. `node` is the already-resolved document when the
/// host has one.
pub fn fresh_tab(path: String, mode: PaneKind, node: Option<NodeId>) -> Tab {
    Tab {
        id: next_tab_id(),
        node,
        path: Some(path),
        mode,
        history: Vec::new(),
        history_ix: 0,
        leaf: None,
        view_state: None,
        pinned: false,
    }
}

/// Puts `tab` after the active one and returns its index.
pub fn place_new_tab(tabs: &mut Vec<Tab>, active: usize, tab: Tab) -> usize {
    let at = (active + 1).min(tabs.len());
    tabs.insert(at, tab);
    at
}

/// Appends a fresh empty tab and returns its active index. Strip `+` actions
/// use append order; navigation-created tabs continue to use `place_new_tab`.
pub fn append_empty_tab(tabs: &mut Vec<Tab>, mode: PaneKind) -> usize {
    tabs.push(Tab::empty(mode));
    tabs.len() - 1
}

/// Removes a tab and keeps the active index on the same tab when possible.
/// The caller decides what an empty tab strip means for its platform.
pub fn remove_tab_at(tabs: &mut Vec<Tab>, active: &mut usize, ix: usize) -> Option<Tab> {
    if ix >= tabs.len() {
        return None;
    }
    let removed = tabs.remove(ix);
    if tabs.is_empty() {
        *active = 0;
    } else if *active >= tabs.len() {
        *active = tabs.len() - 1;
    } else if ix < *active {
        *active -= 1;
    }
    Some(removed)
}

/// What opening a vault path does to the tab strip and its history. Hosts
/// still decide how to load the file, request a lazy body, and focus a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DocumentOpenPlan {
    pub mode: PaneKind,
    pub new_tab: bool,
    pub push_history: bool,
}

pub fn plan_document_open(
    is_markdown: bool,
    is_graph: bool,
    requested_new_tab: bool,
    linked_new_tab: bool,
    current_path: Option<&str>,
    path: &str,
) -> DocumentOpenPlan {
    let mode = if is_markdown {
        PaneKind::EDITOR
    } else if is_graph {
        PaneKind::GRAPH
    } else {
        PaneKind::EDITOR
    };
    let new_tab = requested_new_tab || linked_new_tab;
    DocumentOpenPlan {
        mode,
        new_tab,
        push_history: !new_tab && current_path != Some(path),
    }
}

/// A tab command both hosts implement. The host still owns the view and
/// pane effects; the id, goto target and close semantics are shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCommand {
    NewTab,
    Close,
    CloseOthers,
    CloseGroup,
    UndoClose,
    TogglePin,
    Next,
    Previous,
    Goto(usize),
    SplitVertical,
    SplitHorizontal,
}

/// One action an empty tab offers. Plugin actions are appended by the host.
pub struct EmptyTabAction {
    pub id: &'static str,
    pub label: &'static str,
    pub command: &'static str,
}

pub const EMPTY_TAB_CORE_ACTIONS: &[EmptyTabAction] = &[
    EmptyTabAction {
        id: "empty-new-note",
        label: "New note",
        command: "files:new-file",
    },
    EmptyTabAction {
        id: "empty-go-to-file",
        label: "Go to file",
        command: "switcher:open",
    },
];

/// A core editor/workspace command both hosts run. The host owns the
/// platform effect (a file prompt, a clipboard, a history step).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreCommand {
    SaveFile,
    OpenSearch { replace: bool },
    Switcher,
    Search,
    Back,
    Forward,
    CopyPath,
    DeleteFile,
    NewFile,
    NewFolder,
    MoveFile,
    OpenFiles { reveal: bool },
    EditFileTitle,
}

pub fn core_command(id: &str) -> Option<CoreCommand> {
    Some(match id {
        "editor:save-file" => CoreCommand::SaveFile,
        "editor:open-search" => CoreCommand::OpenSearch { replace: false },
        "editor:open-search-replace" => CoreCommand::OpenSearch { replace: true },
        "switcher:open" => CoreCommand::Switcher,
        "global-search:open" => CoreCommand::Search,
        "app:go-back" => CoreCommand::Back,
        "app:go-forward" => CoreCommand::Forward,
        "workspace:copy-path" => CoreCommand::CopyPath,
        "app:delete-file" => CoreCommand::DeleteFile,
        "files:new-file" => CoreCommand::NewFile,
        "files:new-folder" => CoreCommand::NewFolder,
        "files:move-file" => CoreCommand::MoveFile,
        "files:open" => CoreCommand::OpenFiles { reveal: false },
        "files:reveal-active-file" => CoreCommand::OpenFiles { reveal: true },
        "workspace:edit-file-title" => CoreCommand::EditFileTitle,
        _ => return None,
    })
}

/// Parses a tab command for a strip of `tab_count` tabs.
pub fn tab_command(id: &str, tab_count: usize) -> Option<TabCommand> {
    Some(match id {
        "workspace:new-tab" => TabCommand::NewTab,
        "workspace:close" => TabCommand::Close,
        "workspace:close-others" | "workspace:close-others-tab-group" => TabCommand::CloseOthers,
        "workspace:close-tab-group" => TabCommand::CloseGroup,
        "workspace:undo-close-pane" => TabCommand::UndoClose,
        "workspace:toggle-pin" => TabCommand::TogglePin,
        "workspace:next-tab" => TabCommand::Next,
        "workspace:previous-tab" => TabCommand::Previous,
        "workspace:split-vertical" => TabCommand::SplitVertical,
        "workspace:split-horizontal" => TabCommand::SplitHorizontal,
        id if id.starts_with("workspace:goto-") => {
            TabCommand::Goto(goto_tab_target(id, tab_count)?)
        }
        _ => return None,
    })
}

/// The zero-based tab a goto command names, or `None` when the command is
/// for another tab or the strip has no such tab.
pub fn goto_tab_target(id: &str, tab_count: usize) -> Option<usize> {
    if id == "workspace:goto-last-tab" {
        return tab_count.checked_sub(1);
    }
    let number = id
        .strip_prefix("workspace:goto-tab-")?
        .parse::<usize>()
        .ok()?;
    number.checked_sub(1).filter(|index| *index < tab_count)
}

/// Applies a rename to every tab path and navigation-history path. Editors,
/// fold stores and Vault indexes are host effects and stay with the host.
pub fn rename_tab_paths<'a>(
    tabs: impl IntoIterator<Item = &'a mut Tab>,
    rename: impl Fn(&str) -> Option<String>,
) {
    for tab in tabs {
        if let Some(path) = tab.path.as_mut() {
            if let Some(new) = rename(path) {
                *path = new;
            }
        }
        for entry in &mut tab.history {
            if let Some(new) = rename(&entry.path) {
                entry.path = new;
            }
        }
    }
}

/// Puts a closed tab back at the index it had and makes it active. The index
/// is clamped because the strip may have changed while the tab was gone.
pub fn restore_closed_tab(
    tabs: &mut Vec<Tab>,
    active: &mut usize,
    index: usize,
    tab: Tab,
) -> usize {
    let at = index.min(tabs.len());
    tabs.insert(at, tab);
    *active = at;
    at
}

/// Inserts a transferred tab at a strip boundary and makes it active. The
/// boundary is clamped so a stale drop index safely means append.
pub fn insert_tab_at_boundary(
    tabs: &mut Vec<Tab>,
    active: &mut usize,
    boundary: usize,
    tab: Tab,
) -> usize {
    let index = boundary.min(tabs.len());
    tabs.insert(index, tab);
    *active = index;
    index
}

/// Moves a tab between two distinct tab strips, activates it in the target,
/// and reports whether the source became empty. Both workspace hosts use this
/// transition while retaining ownership of their live view and layout updates.
pub fn transfer_tab_between_strips(
    source_tabs: &mut Vec<Tab>,
    source_active: &mut usize,
    source_index: usize,
    target_tabs: &mut Vec<Tab>,
    target_active: &mut usize,
    boundary: usize,
) -> Option<TabTransferOutcome> {
    let tab = remove_tab_at(source_tabs, source_active, source_index)?;
    let source_empty = source_tabs.is_empty();
    let target_index = insert_tab_at_boundary(target_tabs, target_active, boundary, tab);
    Some(TabTransferOutcome {
        source_empty,
        target_index,
    })
}

/// Moves a tab to the insertion boundary in the same tab strip and activates it.
/// `boundary` is measured in the original list and may equal `tabs.len()` to
/// place the tab last.
pub fn move_tab_to_boundary(
    tabs: &mut Vec<Tab>,
    active: &mut usize,
    source: usize,
    boundary: usize,
) -> Option<usize> {
    if source >= tabs.len() || boundary > tabs.len() {
        return None;
    }
    let tab = tabs.remove(source);
    let destination = if source < boundary {
        boundary - 1
    } else {
        boundary
    };
    tabs.insert(destination, tab);
    *active = destination;
    Some(destination)
}

/// Finds the nearest insertion boundary from measured tab boxes. Each box is
/// `(tab_index, left_x, right_x)` in the same coordinate space as `pointer_x`.
/// Hosts can supply one hovered box for local half-tab hit testing or every
/// box for a strip-wide nearest-edge target.
pub fn nearest_tab_drop_boundary(
    pointer_x: f32,
    tabs: &[(usize, f32, f32)],
) -> Option<(usize, f32)> {
    let (last_index, _, last_right) = tabs.iter().max_by_key(|(index, _, _)| *index)?;
    tabs.iter()
        .map(|(index, left, _)| (*index, *left))
        .chain(std::iter::once((*last_index + 1, *last_right)))
        .min_by(|left, right| {
            (left.1 - pointer_x)
                .abs()
                .total_cmp(&(right.1 - pointer_x).abs())
        })
}

/// Selects a tab index when it is within the current tab list.
pub fn activate_tab_index(tab_count: usize, active: &mut usize, ix: usize) -> bool {
    if ix >= tab_count {
        return false;
    }
    *active = ix;
    true
}

/// A tab-strip context menu action that closes a set of tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabCloseAction {
    Others,
    After,
    All,
}

/// Whether a close action has any meaningful rows for the selected tab.
pub fn tab_close_action_available(
    action: TabCloseAction,
    tab_count: usize,
    selected: usize,
) -> bool {
    match action {
        TabCloseAction::Others | TabCloseAction::All => tab_count > 1,
        TabCloseAction::After => selected.saturating_add(1) < tab_count,
    }
}

/// The pinned-tab rule shared by Desktop and Web tab menus. The active target
/// remains for Close others; Close after preserves tabs through the target;
/// Close all preserves only pinned tabs.
pub fn tab_close_action_keeps(
    action: TabCloseAction,
    index: usize,
    selected: usize,
    tab: &Tab,
) -> bool {
    match action {
        TabCloseAction::Others => index == selected || tab.pinned,
        TabCloseAction::After => index <= selected || tab.pinned,
        TabCloseAction::All => tab.pinned,
    }
}

/// Whether a closed tab can be restored by undo: a tab with a file reopens
/// that file, and a tool tab reopens its view.
pub fn tab_close_restorable(tab: &Tab, tool: bool) -> bool {
    tab.path.is_some() || tool
}

pub use tft_workspace::SplitDirection;

/// Converts a pointer coordinate on one split axis to a normalized position.
/// Returns `None` for invalid geometry so a host can ignore a stale drag.
pub fn normalized_split_position(origin: f64, size: f64, coordinate: f64) -> Option<f64> {
    if !origin.is_finite() || !size.is_finite() || size <= 0.0 || !coordinate.is_finite() {
        return None;
    }
    Some(((coordinate - origin) / size).clamp(0.0, 1.0))
}

/// Rebalances the two children adjacent to a split divider at a normalized
/// pointer position. Shares are preserved for other children and each side
/// keeps at least five percent of the split's total size.
pub fn split_dimensions_at(dimensions: &[f64], before: usize, position: f64) -> Option<Vec<f64>> {
    if before >= dimensions.len().saturating_sub(1)
        || !position.is_finite()
        || dimensions
            .iter()
            .any(|dimension| !dimension.is_finite() || *dimension <= 0.0)
    {
        return None;
    }
    let total = dimensions.iter().sum::<f64>();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let minimum = total * 0.05;
    let pair = dimensions[before] + dimensions[before + 1];
    if pair <= minimum * 2.0 {
        return None;
    }
    let preceding = dimensions[..before].iter().sum::<f64>();
    let first = (position.clamp(0.0, 1.0) * total - preceding).clamp(minimum, pair - minimum);
    let mut resized = dimensions.to_vec();
    resized[before] = first;
    resized[before + 1] = pair - first;
    Some(resized)
}

/// Returns the adjacent tab index, wrapping at either end of a tab strip.
pub fn cycle_tab_index(active: usize, tab_count: usize, forward: bool) -> Option<usize> {
    if tab_count <= 1 {
        return None;
    }
    let active = active.min(tab_count - 1);
    Some(if forward {
        (active + 1) % tab_count
    } else {
        active.checked_sub(1).unwrap_or(tab_count - 1)
    })
}

/// Most-recently-used first order for workspace groups.
///
/// Activating a group moves it to the front; closing one removes it so a
/// later id allocation cannot inherit the closed group's place in the order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecentGroupOrder {
    ids: Vec<u64>,
}

impl RecentGroupOrder {
    pub fn new(ids: impl IntoIterator<Item = u64>) -> Self {
        Self {
            ids: ids.into_iter().collect(),
        }
    }

    /// Moves `id` to the front, without duplicating it.
    pub fn activate(&mut self, id: u64) {
        self.ids.retain(|recent| *recent != id);
        self.ids.insert(0, id);
    }

    pub fn remove(&mut self, id: u64) {
        self.ids.retain(|recent| *recent != id);
    }

    /// Replaces the order, e.g. when a persisted layout is restored.
    pub fn replace(&mut self, ids: impl IntoIterator<Item = u64>) {
        self.ids = ids.into_iter().collect();
    }

    pub fn most_recent(&self) -> Option<u64> {
        self.ids.first().copied()
    }

    pub fn most_recent_matching(&self, mut matches: impl FnMut(u64) -> bool) -> Option<u64> {
        self.ids.iter().copied().find(|id| matches(*id))
    }

    /// The first of `candidates` that appears in this order, or the first
    /// candidate when none does.
    pub fn first_among(&self, candidates: &[u64]) -> Option<u64> {
        self.ids
            .iter()
            .copied()
            .find(|id| candidates.contains(id))
            .or_else(|| candidates.first().copied())
    }

    pub fn iter(&self) -> std::slice::Iter<'_, u64> {
        self.ids.iter()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    Group(u64),
    Split {
        direction: SplitDirection,
        children: Vec<Layout>,
        node: Map<String, Value>,
    },
}

impl Layout {
    pub fn split(direction: SplitDirection, children: Vec<Layout>) -> Layout {
        Self::split_with_node(
            direction,
            children,
            Map::from_iter([
                ("id".to_string(), json!(0)),
                ("type".to_string(), json!("split")),
            ]),
        )
    }

    /// Creates a split with metadata supplied by the host that persists layouts.
    pub fn split_with_node(
        direction: SplitDirection,
        children: Vec<Layout>,
        node: Map<String, Value>,
    ) -> Layout {
        Layout::Split {
            direction,
            children,
            node,
        }
    }

    pub fn groups(&self, out: &mut Vec<u64>) {
        match self {
            Layout::Group(id) => out.push(*id),
            Layout::Split { children, .. } => children.iter().for_each(|c| c.groups(out)),
        }
    }

    pub fn top_right(&self) -> Option<u64> {
        match self {
            Layout::Group(id) => Some(*id),
            Layout::Split {
                direction,
                children,
                ..
            } => match direction {
                SplitDirection::Vertical => children.last()?.top_right(),
                SplitDirection::Horizontal => children.first()?.top_right(),
            },
        }
    }

    pub fn contains(&self, id: u64) -> bool {
        match self {
            Layout::Group(g) => *g == id,
            Layout::Split { children, .. } => children.iter().any(|c| c.contains(id)),
        }
    }

    pub fn path_to(&self, id: u64) -> Option<Vec<usize>> {
        match self {
            Layout::Group(g) => (*g == id).then(Vec::new),
            Layout::Split { children, .. } => children.iter().enumerate().find_map(|(ix, c)| {
                let mut path = c.path_to(id)?;
                path.insert(0, ix);
                Some(path)
            }),
        }
    }

    pub fn node_at(&self, path: &[usize]) -> Option<&Layout> {
        match path.split_first() {
            None => Some(self),
            Some((ix, rest)) => match self {
                Layout::Split { children, .. } => children.get(*ix)?.node_at(rest),
                Layout::Group(_) => None,
            },
        }
    }

    pub fn node_at_mut(&mut self, path: &[usize]) -> Option<&mut Layout> {
        match path.split_first() {
            None => Some(self),
            Some((ix, rest)) => match self {
                Layout::Split { children, .. } => children.get_mut(*ix)?.node_at_mut(rest),
                Layout::Group(_) => None,
            },
        }
    }

    pub fn insert_beside(
        &mut self,
        id: u64,
        new: u64,
        direction: SplitDirection,
        after: bool,
    ) -> Option<bool> {
        self.insert_beside_with_node(
            id,
            new,
            direction,
            after,
            Map::from_iter([
                ("id".to_string(), json!(0)),
                ("type".to_string(), json!("split")),
            ]),
        )
    }

    /// Inserts a group beside another, using host-supplied metadata if a new split is needed.
    pub fn insert_beside_with_node(
        &mut self,
        id: u64,
        new: u64,
        direction: SplitDirection,
        after: bool,
        split_node: Map<String, Value>,
    ) -> Option<bool> {
        let Layout::Split {
            direction: own,
            children,
            node,
        } = self
        else {
            return None;
        };
        let ix = children.iter().position(|c| c.contains(id))?;
        if matches!(children[ix], Layout::Group(g) if g == id) {
            if *own == direction {
                let old_len = children.len();
                let insertion = if after { ix + 1 } else { ix };
                let dimensions = layout_dimensions(node, old_len);
                children.insert(insertion, Layout::Group(new));
                if let Some(mut dimensions) = dimensions {
                    let half = dimensions[ix] / 2.0;
                    dimensions[ix] = half;
                    dimensions.insert(insertion, half);
                    node.insert("dimensions".into(), json!(dimensions));
                }
                return Some(false);
            }
            let pair = if after {
                vec![Layout::Group(id), Layout::Group(new)]
            } else {
                vec![Layout::Group(new), Layout::Group(id)]
            };
            children[ix] = Layout::split_with_node(direction, pair, split_node);
            return Some(true);
        }
        children[ix].insert_beside_with_node(id, new, direction, after, split_node)
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let Layout::Split { children, node, .. } = self else {
            return false;
        };
        let Some(ix) = children.iter().position(|c| c.contains(id)) else {
            return false;
        };
        if matches!(children[ix], Layout::Group(g) if g == id) {
            let old_len = children.len();
            let dimensions = layout_dimensions(node, old_len);
            children.remove(ix);
            if let Some(mut dimensions) = dimensions {
                dimensions.remove(ix);
                node.insert("dimensions".into(), json!(dimensions));
            }
            return true;
        }
        let removed = children[ix].remove(id);
        if removed && matches!(&children[ix], Layout::Split { children, .. } if children.is_empty())
        {
            let old_len = children.len();
            let dimensions = layout_dimensions(node, old_len);
            children.remove(ix);
            if let Some(mut dimensions) = dimensions {
                dimensions.remove(ix);
                node.insert("dimensions".into(), json!(dimensions));
            }
        }
        removed
    }

    /// Returns the nearest sibling group set in the requested direction.
    pub fn neighbors(&self, id: u64, direction: SplitDirection, forward: bool) -> Vec<u64> {
        let Some(path) = self.path_to(id) else {
            return Vec::new();
        };
        for depth in (0..path.len()).rev() {
            let Some(Layout::Split {
                direction: own,
                children,
                ..
            }) = self.node_at(&path[..depth])
            else {
                continue;
            };
            if *own != direction {
                continue;
            }
            let ix = path[depth];
            let sibling = if forward {
                children.get(ix + 1)
            } else {
                ix.checked_sub(1).and_then(|i| children.get(i))
            };
            if let Some(sibling) = sibling {
                let mut out = Vec::new();
                sibling.groups(&mut out);
                return out;
            }
        }
        Vec::new()
    }
}

/// Reads only a well-formed child-size vector. Unknown or malformed layout
/// metadata is left untouched so a host can retain its own representation.
fn layout_dimensions(node: &Map<String, Value>, child_count: usize) -> Option<Vec<f64>> {
    let dimensions = node.get("dimensions")?.as_array()?;
    if dimensions.len() != child_count {
        return None;
    }
    let dimensions = dimensions
        .iter()
        .map(|value| value.as_f64())
        .collect::<Option<Vec<_>>>()?;
    dimensions
        .iter()
        .all(|dimension| dimension.is_finite() && *dimension > 0.0)
        .then_some(dimensions)
}

#[derive(Debug, Clone, PartialEq)]
pub struct TabGroup {
    pub id: u64,
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
    pub detached: Option<String>,
    pub node: Map<String, Value>,
}

impl TabGroup {
    pub fn new(id: u64, mode: PaneKind) -> Self {
        Self {
            id,
            tabs: vec![Tab::empty(mode)],
            active_tab: 0,
            detached: None,
            node: Map::new(),
        }
    }

    pub fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.active_tab)
    }

    pub fn active_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// Selects a tab by its current strip index.
    pub fn activate(&mut self, ix: usize) -> bool {
        activate_tab_index(self.tabs.len(), &mut self.active_tab, ix)
    }

    /// Places `tab` after the active one without changing the active tab.
    pub fn insert_new_tab(&mut self, tab: Tab) -> usize {
        place_new_tab(&mut self.tabs, self.active_tab, tab)
    }

    /// Places `tab` after the active one and makes it active.
    pub fn place_new_tab(&mut self, tab: Tab) -> usize {
        let at = self.insert_new_tab(tab);
        self.active_tab = at;
        at
    }

    pub fn mode(&self) -> PaneKind {
        self.active()
            .map(|tab| tab.mode)
            .unwrap_or(PaneKind::EDITOR)
    }

    pub fn set_mode(&mut self, mode: PaneKind) {
        if let Some(tab) = self.active_mut() {
            tab.mode = mode;
        }
    }

    pub fn current(&self) -> Option<&str> {
        self.active().and_then(|tab| tab.path.as_deref())
    }

    pub fn set_current(&mut self, path: Option<String>) {
        if let Some(tab) = self.active_mut() {
            tab.path = path;
        }
    }

    pub fn history(&self) -> &[HistoryEntry] {
        self.active()
            .map(|tab| tab.history.as_slice())
            .unwrap_or(&[])
    }

    pub fn history_mut(&mut self) -> &mut Vec<HistoryEntry> {
        self.active_mut()
            .map(|tab| &mut tab.history)
            .expect("an active group always has a tab")
    }

    pub fn history_ix(&self) -> usize {
        self.active().map_or(0, |tab| tab.history_ix)
    }

    pub fn set_history_ix(&mut self, ix: usize) {
        if let Some(tab) = self.active_mut() {
            tab.history_ix = ix;
        }
    }

    pub fn push_history(&mut self, entry: HistoryEntry) {
        let tab = self.active_mut().expect("an active group always has a tab");
        push_history_entry(&mut tab.history, &mut tab.history_ix, entry);
    }

    pub fn tab_snapshots(&self) -> Vec<Tab> {
        self.tabs.clone()
    }

    pub fn copy_of_active_tab(&self) -> Tab {
        let Some(tab) = self.active() else {
            return Tab::empty(self.mode());
        };
        Tab {
            id: next_tab_id(),
            node: None,
            path: tab.path.clone(),
            mode: tab.mode,
            history: tab.history.clone(),
            history_ix: tab.history_ix,
            leaf: None,
            view_state: tab.view_state.clone(),
            pinned: false,
        }
    }

    pub fn active_tab_pinned(&self) -> bool {
        self.active().is_some_and(|tab| tab.pinned)
    }

    /// Toggles a tab's pinned state and returns the new value.
    pub fn toggle_pin(&mut self, ix: usize) -> Option<bool> {
        let tab = self.tabs.get_mut(ix)?;
        tab.pinned = !tab.pinned;
        Some(tab.pinned)
    }

    pub fn open(&mut self, path: String, mode: PaneKind) -> usize {
        self.open_target(None, path, mode)
    }

    pub fn open_node(&mut self, node: NodeId, path: String, mode: PaneKind) -> usize {
        self.open_target(Some(node), path, mode)
    }

    /// Opens a fresh tab for `node`, even when another tab already shows it.
    pub fn open_node_in_new_tab(&mut self, node: NodeId, path: String, mode: PaneKind) -> usize {
        let mut tab = Tab::unloaded(path, mode);
        tab.node = Some(node);
        if let Some(entry) = tab.history.last_mut() {
            entry.node = Some(node);
        }
        let at = place_new_tab(&mut self.tabs, self.active_tab, tab);
        self.active_tab = at;
        at
    }

    /// Navigates the active tab to a node and appends its navigation history.
    pub fn navigate_node(&mut self, node: NodeId, path: String, mode: PaneKind) -> bool {
        let Some(tab) = self.active_mut() else {
            return false;
        };
        tab.open_node(node, path, mode, 0);
        true
    }

    pub fn back(&mut self) -> Option<HistoryEntry> {
        self.active_mut()?.back().cloned()
    }

    pub fn forward(&mut self) -> Option<HistoryEntry> {
        self.active_mut()?.forward().cloned()
    }

    fn open_target(&mut self, node: Option<NodeId>, path: String, mode: PaneKind) -> usize {
        let existing = match node {
            Some(node) => self.tabs.iter().position(|tab| tab.node == Some(node)),
            None => self
                .tabs
                .iter()
                .position(|tab| tab.node.is_none() && tab.path.as_deref() == Some(path.as_str())),
        };
        if let Some(ix) = existing {
            self.active_tab = ix;
            if let Some(tab) = self.tabs.get_mut(ix) {
                tab.mode = mode;
                tab.path = Some(path.clone());
                if let Some(entry) = current_history_entry_mut(&mut tab.history, tab.history_ix) {
                    entry.path = path;
                }
            }
            return ix;
        }
        let mut tab = Tab::unloaded(path, mode);
        tab.node = node;
        if let Some(entry) = tab.history.last_mut() {
            entry.node = node;
        }
        let at = place_new_tab(&mut self.tabs, self.active_tab, tab);
        self.active_tab = at;
        at
    }

    /// Removes a tab and returns it for the closed-tab history. Unlike
    /// [`Self::close`], an empty strip is left empty: the host decides whether
    /// that means a fresh empty tab or a closed group.
    pub fn close_tab(&mut self, ix: usize) -> Option<ClosedTab> {
        let tab = remove_tab_at(&mut self.tabs, &mut self.active_tab, ix)?;
        Some(ClosedTab { index: ix, tab })
    }

    /// Closes every tab `keep` rejects. The tab that was active stays active
    /// when it survives; otherwise `prefer` (kept index) wins, then the
    /// surviving tab that took its place, then the first. An empty result
    /// leaves one empty editor tab.
    pub fn close_tabs_keeping(
        &mut self,
        keep: impl Fn(usize, &Tab) -> bool,
        prefer: Option<usize>,
    ) -> CloseTabsOutcome {
        let old_active = self.active_tab;
        let mut kept = Vec::new();
        let mut closed = Vec::new();
        let (mut preferred, mut was_active) = (None, None);
        for (index, tab) in std::mem::take(&mut self.tabs).into_iter().enumerate() {
            if keep(index, &tab) {
                if Some(index) == prefer {
                    preferred = Some(kept.len());
                }
                if index == old_active {
                    was_active = Some(kept.len());
                }
                kept.push(tab);
            } else {
                closed.push(ClosedTab { index, tab });
            }
        }
        if kept.is_empty() {
            kept.push(Tab::empty(PaneKind::EDITOR));
        }
        self.tabs = kept;
        let active = preferred.or(was_active).unwrap_or(0);
        self.active_tab = active;
        CloseTabsOutcome {
            closed,
            kept_active: was_active == Some(active),
        }
    }

    /// Empties the strip, keeping each tab's index for a group close.
    pub fn drain_tabs(&mut self) -> Vec<ClosedTab> {
        let tabs = std::mem::take(&mut self.tabs);
        self.active_tab = 0;
        tabs.into_iter()
            .enumerate()
            .map(|(index, tab)| ClosedTab { index, tab })
            .collect()
    }

    pub fn restore_closed(&mut self, index: usize, tab: Tab) -> usize {
        restore_closed_tab(&mut self.tabs, &mut self.active_tab, index, tab)
    }

    pub fn close(&mut self, ix: usize) -> bool {
        if self.close_tab(ix).is_none() {
            return false;
        }
        if self.tabs.is_empty() {
            self.tabs.push(Tab::empty(PaneKind::EDITOR));
        }
        true
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceModel {
    pub groups: Vec<TabGroup>,
    pub layout: Layout,
    pub active_group: u64,
    pub sidebar: WorkspaceSidebarState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabTransferOutcome {
    pub source_empty: bool,
    pub target_index: usize,
}

impl WorkspaceModel {
    pub fn new(mode: PaneKind) -> Self {
        let id = 1;
        Self {
            groups: vec![TabGroup::new(id, mode)],
            layout: Layout::split(SplitDirection::Vertical, vec![Layout::Group(id)]),
            active_group: id,
            sidebar: WorkspaceSidebarState::default(),
        }
    }

    pub fn group(&self, id: u64) -> Option<&TabGroup> {
        self.groups.iter().find(|g| g.id == id)
    }

    pub fn group_mut(&mut self, id: u64) -> Option<&mut TabGroup> {
        self.groups.iter_mut().find(|g| g.id == id)
    }

    pub fn active(&self) -> Option<&TabGroup> {
        self.group(self.active_group)
    }

    pub fn active_mut(&mut self) -> Option<&mut TabGroup> {
        self.group_mut(self.active_group)
    }

    /// Activates a group only when it is present in both the model and layout.
    pub fn activate_group(&mut self, group: u64) -> bool {
        if self.group(group).is_none() {
            return false;
        }
        self.active_group = group;
        true
    }

    pub fn open(&mut self, group: u64, path: String, mode: PaneKind) -> Option<usize> {
        self.group_mut(group).map(|g| g.open(path, mode))
    }

    pub fn open_node(
        &mut self,
        group: u64,
        node: NodeId,
        path: String,
        mode: PaneKind,
    ) -> Option<usize> {
        self.group_mut(group).map(|g| g.open_node(node, path, mode))
    }

    pub fn open_node_in_new_tab(
        &mut self,
        group: u64,
        node: NodeId,
        path: String,
        mode: PaneKind,
    ) -> Option<usize> {
        self.group_mut(group)
            .map(|g| g.open_node_in_new_tab(node, path, mode))
    }

    /// Appends an empty tab to the active group and makes it active.
    pub fn new_tab(&mut self, mode: PaneKind) -> Option<usize> {
        let group = self.active_mut()?;
        let index = append_empty_tab(&mut group.tabs, mode);
        group.active_tab = index;
        Some(index)
    }

    pub fn navigate_node(
        &mut self,
        group: u64,
        node: NodeId,
        path: String,
        mode: PaneKind,
    ) -> bool {
        self.group_mut(group)
            .is_some_and(|g| g.navigate_node(node, path, mode))
    }

    pub fn back(&mut self, group: u64) -> Option<HistoryEntry> {
        self.group_mut(group)?.back()
    }

    pub fn forward(&mut self, group: u64) -> Option<HistoryEntry> {
        self.group_mut(group)?.forward()
    }

    pub fn close(&mut self, group: u64, ix: usize) -> bool {
        self.group_mut(group).is_some_and(|g| g.close(ix))
    }

    pub fn close_tab(&mut self, group: u64, ix: usize) -> Option<ClosedTab> {
        self.group_mut(group)?.close_tab(ix)
    }

    pub fn restore_closed(&mut self, group: u64, index: usize, tab: Tab) -> Option<usize> {
        Some(self.group_mut(group)?.restore_closed(index, tab))
    }

    pub fn activate_tab(&mut self, group: u64, ix: usize) -> bool {
        self.group_mut(group).is_some_and(|g| g.activate(ix))
    }

    pub fn toggle_tab_pin(&mut self, group: u64, ix: usize) -> Option<bool> {
        self.group_mut(group)?.toggle_pin(ix)
    }

    /// The id the next group gets. Hosts that allocate ids for popouts use
    /// this so every group in the model stays distinct.
    pub fn next_group_id(&self) -> u64 {
        self.groups.iter().map(|g| g.id).max().unwrap_or(0) + 1
    }

    pub fn split(&mut self, group: u64, direction: SplitDirection, after: bool) -> Option<u64> {
        if !workspace_can_split(self.groups.len()) {
            return None;
        }
        let new = self.next_group_id();
        let before = self.group(group)?.active()?.mode;
        self.layout.insert_beside(group, new, direction, after)?;
        self.groups.push(TabGroup::new(new, before));
        self.active_group = new;
        Some(new)
    }

    /// Splits beside `group`, copies its current tab into the new group, and
    /// activates that group. Host views are created separately from the
    /// returned group state.
    pub fn split_with_active_tab(
        &mut self,
        group: u64,
        direction: SplitDirection,
        after: bool,
    ) -> Option<u64> {
        let active = self.group(group)?.copy_of_active_tab();
        let new = self.split(group, direction, after)?;
        let target = self.group_mut(new)?;
        target.tabs = vec![active];
        target.active_tab = 0;
        Some(new)
    }

    /// Splits `beside` and moves tab `source_index` from `source_group` into
    /// the new group. Unlike `split_with_active_tab` this moves the dragged
    /// tab rather than duplicating the active one.
    pub fn split_with_tab(
        &mut self,
        source_group: u64,
        source_index: usize,
        beside: u64,
        direction: SplitDirection,
        after: bool,
    ) -> Option<(u64, Tab)> {
        if !workspace_can_split(self.groups.len()) {
            return None;
        }
        let source_len = self.group(source_group)?.tabs.len();
        if source_group == beside && source_len <= 1 {
            return None;
        }
        let (tab, source_empty) = {
            let group = self.group_mut(source_group)?;
            let tab = remove_tab_at(&mut group.tabs, &mut group.active_tab, source_index)?;
            let empty = group.tabs.is_empty();
            (tab, empty)
        };
        let new_group = self.split(beside, direction, after)?;
        let target = self.group_mut(new_group)?;
        target.tabs = vec![tab.clone()];
        target.active_tab = 0;
        if source_empty && source_group != beside {
            self.close_group(source_group);
        }
        self.activate_group(new_group);
        Some((new_group, tab))
    }

    /// Removes a group and returns its tabs for the closed-tab history. The
    /// last group is left alone; the host resets it to an empty tab instead.
    pub fn take_group(&mut self, group: u64) -> Option<Vec<ClosedTab>> {
        if self.groups.len() <= 1 {
            return None;
        }
        let index = self.groups.iter().position(|g| g.id == group)?;
        // A popout's group is not in the main layout; removing it there is a
        // no-op and the group still leaves the model.
        self.layout.remove(group);
        let mut removed = self.groups.remove(index);
        let closed = removed.drain_tabs();
        if self.active_group == group {
            let mut ids = Vec::new();
            self.layout.groups(&mut ids);
            self.active_group = ids
                .first()
                .copied()
                .or_else(|| self.groups.first().map(|group| group.id))
                .unwrap_or(1);
        }
        Some(closed)
    }

    pub fn close_group(&mut self, group: u64) -> bool {
        self.take_group(group).is_some()
    }

    /// Resizes the two children adjacent to a divider in the layout tree.
    /// `position` is normalized across the whole split and the same minimum
    /// pane share used by both hosts is enforced by `split_dimensions_at`.
    pub fn resize_split_at(&mut self, path: &[usize], before: usize, position: f64) -> bool {
        let Some(Layout::Split { children, node, .. }) = self.layout.node_at(path) else {
            return false;
        };
        let count = children.len();
        let dimensions = layout_dimensions(node, count).unwrap_or_else(|| vec![1.0; count]);
        let Some(dimensions) = split_dimensions_at(&dimensions, before, position) else {
            return false;
        };
        let Some(Layout::Split { node, .. }) = self.layout.node_at_mut(path) else {
            return false;
        };
        node.insert("dimensions".into(), json!(dimensions));
        true
    }

    /// Transfers a tab between distinct groups, activates it in the target,
    /// and removes the source group if its last tab moved away. UI hosts keep
    /// ownership of editor/view synchronization and persistence.
    pub fn transfer_tab(
        &mut self,
        source_group: u64,
        source_index: usize,
        target_group: u64,
        boundary: usize,
    ) -> Option<TabTransferOutcome> {
        if source_group == target_group
            || self.group(source_group).is_none()
            || self.group(target_group).is_none()
            || !self.layout.contains(source_group)
            || !self.layout.contains(target_group)
        {
            return None;
        }
        let source_index_in_model = self
            .groups
            .iter()
            .position(|group| group.id == source_group)?;
        let target_index_in_model = self
            .groups
            .iter()
            .position(|group| group.id == target_group)?;
        let outcome = if source_index_in_model < target_index_in_model {
            let (left, right) = self.groups.split_at_mut(target_index_in_model);
            transfer_tab_between_strips(
                &mut left[source_index_in_model].tabs,
                &mut left[source_index_in_model].active_tab,
                source_index,
                &mut right[0].tabs,
                &mut right[0].active_tab,
                boundary,
            )?
        } else {
            let (left, right) = self.groups.split_at_mut(source_index_in_model);
            transfer_tab_between_strips(
                &mut right[0].tabs,
                &mut right[0].active_tab,
                source_index,
                &mut left[target_index_in_model].tabs,
                &mut left[target_index_in_model].active_tab,
                boundary,
            )?
        };
        let source_empty = outcome.source_empty;
        if source_empty && !self.close_group(source_group) {
            return None;
        }
        if !self.activate_group(target_group) {
            return None;
        }
        Some(TabTransferOutcome {
            source_empty,
            target_index: outcome.target_index,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_view_modes_round_trip_through_pane_kinds() {
        for kind in [
            PaneKind::GRAPH,
            PaneKind::SEARCH,
            PaneKind::TERMINAL,
            PaneKind::BROWSER,
        ] {
            let mode = kind;
            assert_eq!(mode.as_str(), kind.as_str());
            assert_eq!(PaneKind::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(PaneKind::parse("editing"), Some(PaneKind::EDITOR));
        assert_eq!(PaneKind::parse("source"), None);
        assert_eq!(PaneKind::parse("reading"), None);
    }

    #[test]
    fn recent_group_order_moves_activation_to_the_front_once() {
        let mut order = RecentGroupOrder::new([0, 1, 2]);
        order.activate(1);
        assert_eq!(order.iter().copied().collect::<Vec<_>>(), vec![1, 0, 2]);
        order.activate(1);
        assert_eq!(order.iter().copied().collect::<Vec<_>>(), vec![1, 0, 2]);
        assert_eq!(order.most_recent(), Some(1));
        assert_eq!(order.most_recent_matching(|id| id % 2 == 0), Some(0));
        assert_eq!(order.first_among(&[2, 3]), Some(2));
        assert_eq!(order.first_among(&[4, 5]), Some(4));
        assert_eq!(order.first_among(&[]), None);
    }

    #[test]
    fn closing_and_restoring_a_tab_keeps_its_position() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group.open("A.md".into(), PaneKind::EDITOR);
        group.open("B.md".into(), PaneKind::EDITOR);
        let closed = group.close_tab(1).unwrap();
        assert_eq!(closed.index, 1);
        assert_eq!(closed.tab.path.as_deref(), Some("A.md"));
        assert_eq!(group.tabs.len(), 2);
        group.restore_closed(closed.index, closed.tab);
        assert_eq!(group.active_tab, 1);
        assert_eq!(group.tabs[1].path.as_deref(), Some("A.md"));
    }

    #[test]
    fn core_commands_parse_the_same_ids_for_every_host() {
        assert_eq!(
            core_command("editor:save-file"),
            Some(CoreCommand::SaveFile)
        );
        assert_eq!(
            core_command("editor:open-search-replace"),
            Some(CoreCommand::OpenSearch { replace: true })
        );
        assert_eq!(
            core_command("files:reveal-active-file"),
            Some(CoreCommand::OpenFiles { reveal: true })
        );
        assert_eq!(core_command("app:go-back"), Some(CoreCommand::Back));
        assert_eq!(
            core_command("workspace:edit-file-title"),
            Some(CoreCommand::EditFileTitle)
        );
        assert_eq!(core_command("workspace:close"), None);
    }

    #[test]
    fn tab_commands_parse_the_same_ids_for_every_host() {
        assert_eq!(
            tab_command("workspace:new-tab", 2),
            Some(TabCommand::NewTab)
        );
        assert_eq!(tab_command("workspace:close", 2), Some(TabCommand::Close));
        assert_eq!(
            tab_command("workspace:close-others-tab-group", 2),
            Some(TabCommand::CloseOthers)
        );
        assert_eq!(
            tab_command("workspace:goto-tab-2", 3),
            Some(TabCommand::Goto(1))
        );
        assert_eq!(
            tab_command("workspace:goto-last-tab", 3),
            Some(TabCommand::Goto(2))
        );
        assert_eq!(tab_command("workspace:goto-tab-4", 3), None);
        assert_eq!(tab_command("workspace:goto-last-tab", 0), None);
        assert_eq!(tab_command("workspace:copy-path", 3), None);
    }

    #[test]
    fn a_fresh_tab_starts_with_no_history_on_both_hosts() {
        use tft_domain::NodeId;
        let tab = fresh_tab("A.md".into(), PaneKind::EDITOR, Some(NodeId(7)));
        assert_eq!(tab.path.as_deref(), Some("A.md"));
        assert_eq!(tab.node, Some(NodeId(7)));
        assert!(tab.history.is_empty());
        assert_eq!(tab.history_ix, 0);
    }

    #[test]
    fn tab_ids_are_unique_and_active_indices_stay_in_range() {
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        model.open(1, "A.md".into(), PaneKind::EDITOR);
        model.open(1, "B.md".into(), PaneKind::EDITOR);
        model.group_mut(1).unwrap().active_tab = 1;
        let new = model
            .split_with_active_tab(1, SplitDirection::Vertical, true)
            .unwrap();
        model
            .transfer_tab(1, 0, new, 1)
            .expect("transfer into the split");

        let mut ids = std::collections::HashSet::new();
        for group in &model.groups {
            assert!(!group.tabs.is_empty());
            assert!(group.active_tab < group.tabs.len());
            for tab in &group.tabs {
                assert!(ids.insert(tab.id), "duplicate tab id");
            }
        }
        assert!(model
            .groups
            .iter()
            .any(|group| group.id == model.active_group));
    }

    #[test]
    fn a_split_copies_the_active_tab_without_its_node() {
        use tft_domain::NodeId;
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        let group = model.active_mut().unwrap();
        group.tabs = vec![Tab::unloaded("A.md".into(), PaneKind::EDITOR)];
        group.tabs[0].node = Some(NodeId(7));
        group.active_tab = 0;
        let original_id = group.tabs[0].id;
        let new = model
            .split_with_active_tab(1, SplitDirection::Vertical, true)
            .unwrap();
        let copy = model.group(new).unwrap().active().unwrap();
        assert_ne!(copy.id, original_id);
        assert_eq!(copy.path.as_deref(), Some("A.md"));
        assert_eq!(copy.node, None);
        assert_eq!(copy.history.len(), 1);
    }

    #[test]
    fn a_host_can_bind_a_split_copy_to_its_resolved_node() {
        use tft_domain::NodeId;
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        let group = model.active_mut().unwrap();
        group.tabs = vec![Tab::unloaded("A.md".into(), PaneKind::EDITOR)];
        group.tabs[0].node = Some(NodeId(7));
        group.active_tab = 0;
        let new = model
            .split_with_active_tab(1, SplitDirection::Vertical, true)
            .unwrap();

        let copy = model.group_mut(new).unwrap().active_mut().unwrap();
        copy.bind_node(NodeId(7));

        assert_eq!(copy.node, Some(NodeId(7)));
        assert_eq!(copy.history[0].node, Some(NodeId(7)));
    }

    #[test]
    fn closing_tabs_but_keeps_the_active_or_preferred_tab() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group.tabs = ["A.md", "B.md", "C.md"]
            .into_iter()
            .map(|path| Tab::unloaded(path.into(), PaneKind::EDITOR))
            .collect();
        group.active_tab = 1;

        let outcome = group.close_tabs_keeping(|index, _| index != 2, None);
        assert_eq!(outcome.closed.len(), 1);
        assert_eq!(outcome.closed[0].index, 2);
        assert!(outcome.kept_active);
        assert_eq!(group.active_tab, 1);
        assert_eq!(group.tabs.len(), 2);

        // The active tab is gone: the first survivor takes over unless a
        // kept index is preferred.
        let outcome = group.close_tabs_keeping(|index, _| index == 0, None);
        assert!(!outcome.kept_active);
        assert_eq!(group.active_tab, 0);
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.tabs[0].path.as_deref(), Some("A.md"));

        let mut preferred = TabGroup::new(1, PaneKind::EDITOR);
        preferred.tabs = ["A.md", "B.md", "C.md"]
            .into_iter()
            .map(|path| Tab::unloaded(path.into(), PaneKind::EDITOR))
            .collect();
        preferred.active_tab = 0;
        let outcome = preferred.close_tabs_keeping(|index, _| index != 1, Some(2));
        assert_eq!(outcome.closed[0].index, 1);
        assert!(!outcome.kept_active);
        assert_eq!(preferred.active_tab, 1);
        assert_eq!(
            preferred.tabs[preferred.active_tab].path.as_deref(),
            Some("C.md")
        );
    }

    #[test]
    fn closing_the_only_tab_can_leave_the_strip_empty_or_add_one() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        let closed = group.close_tab(0).unwrap();
        assert!(group.tabs.is_empty());
        group.restore_closed(closed.index, closed.tab);
        group.close(0);
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.tabs[0].mode, PaneKind::EDITOR);
    }

    #[test]
    fn taking_a_group_returns_every_tab_it_closed() {
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        model.open(1, "A.md".into(), PaneKind::EDITOR);
        let group = model
            .split_with_active_tab(1, SplitDirection::Vertical, true)
            .unwrap();
        let closed = model.take_group(group).unwrap();
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].tab.path.as_deref(), Some("A.md"));
        assert!(model.group(group).is_none());
        assert!(model.take_group(1).is_none(), "the last group stays");
    }

    #[test]
    fn goto_commands_name_a_zero_based_tab_within_the_strip() {
        assert_eq!(goto_tab_target("workspace:goto-tab-1", 3), Some(0));
        assert_eq!(goto_tab_target("workspace:goto-tab-3", 3), Some(2));
        assert_eq!(goto_tab_target("workspace:goto-tab-4", 3), None);
        assert_eq!(goto_tab_target("workspace:goto-last-tab", 3), Some(2));
        assert_eq!(goto_tab_target("workspace:goto-last-tab", 0), None);
        assert_eq!(goto_tab_target("workspace:new-tab", 3), None);
    }

    #[test]
    fn opening_a_document_keeps_the_mode_and_history_rule_in_one_place() {
        let markdown = plan_document_open(true, false, false, false, Some("A.md"), "B.md");
        assert_eq!(markdown.mode, PaneKind::EDITOR);
        assert!(!markdown.new_tab);
        assert!(markdown.push_history, "a different note is a history step");

        let same = plan_document_open(true, false, false, false, Some("A.md"), "A.md");
        assert!(!same.push_history);

        let graph = plan_document_open(false, true, false, true, Some("A.md"), "B.graph");
        assert_eq!(graph.mode, PaneKind::GRAPH);
        assert!(graph.new_tab);
        assert!(!graph.push_history);
    }

    #[test]
    fn a_rename_follows_tab_paths_and_history() {
        let mut tab = Tab::unloaded("Folder/Note.md".into(), PaneKind::EDITOR);
        tab.history
            .push(HistoryEntry::new("Other.md".into(), PaneKind::EDITOR));
        rename_tab_paths(std::iter::once(&mut tab), |path| match path {
            "Folder/Note.md" => Some("Renamed/Note.md".into()),
            "Other.md" => Some("Moved.md".into()),
            _ => None,
        });
        assert_eq!(tab.path.as_deref(), Some("Renamed/Note.md"));
        assert_eq!(tab.history[0].path, "Renamed/Note.md");
        assert_eq!(tab.history[1].path, "Moved.md");
    }

    #[test]
    fn a_tab_focus_names_the_view_that_takes_the_keyboard() {
        let mut tab = Tab::empty(PaneKind::EDITOR);
        assert_eq!(tab_focus(&tab), TabFocus::Editor);
        tab.mode = PaneKind::GRAPH;
        assert_eq!(tab_focus(&tab), TabFocus::View(PaneKind::GRAPH));
        tab.mode = PaneKind::EMPTY;
        assert_eq!(tab_focus(&tab), TabFocus::Editor);
    }

    #[test]
    fn a_closed_tab_is_restorable_with_a_file_or_a_tool_view() {
        let mut tab = Tab::empty(PaneKind::EDITOR);
        assert!(!tab_close_restorable(&tab, false));
        tab.path = Some("Note.md".into());
        assert!(tab_close_restorable(&tab, false));
        assert!(tab_close_restorable(&Tab::empty(PaneKind::EDITOR), true));
    }

    #[test]
    fn closing_a_group_forgets_its_place_in_the_order() {
        let mut order = RecentGroupOrder::new([2, 1, 0]);
        order.remove(1);
        assert_eq!(order.iter().copied().collect::<Vec<_>>(), vec![2, 0]);
        assert_eq!(order.most_recent_matching(|id| id == 1), None);
        order.replace([5, 4]);
        assert_eq!(order.most_recent(), Some(5));
    }

    #[test]
    fn tabs_open_after_active_and_close_without_losing_one() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group.open("A.md".into(), PaneKind::EDITOR);
        group.open("B.md".into(), PaneKind::EDITOR);
        assert_eq!(group.tabs.len(), 3);
        assert_eq!(group.active().unwrap().path.as_deref(), Some("B.md"));
        assert!(group.close(2));
        assert_eq!(group.tabs.len(), 2);
        assert!(group.close(1));
        assert!(group.close(0));
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.active().unwrap().path, None);
    }

    #[test]
    fn linked_new_tab_keeps_existing_node_tab_and_opens_duplicate_after_active() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group
            .active_mut()
            .unwrap()
            .open_node(NodeId(1), "A.md".into(), PaneKind::EDITOR, 0);
        group.open_node(NodeId(2), "B.md".into(), PaneKind::EDITOR);

        let ix = group.open_node_in_new_tab(NodeId(2), "B.md".into(), PaneKind::EDITOR);

        assert_eq!(ix, 2);
        assert_eq!(group.tabs.len(), 3);
        assert_eq!(group.tabs[1].node, Some(NodeId(2)));
        assert_eq!(group.tabs[2].node, Some(NodeId(2)));
        assert_eq!(group.active_tab, 2);
        assert_eq!(group.active().unwrap().history[0].node, Some(NodeId(2)));
    }

    #[test]
    fn following_a_link_and_history_navigation_stay_in_the_active_tab() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group
            .active_mut()
            .unwrap()
            .open_node(NodeId(1), "A.md".into(), PaneKind::EDITOR, 0);
        assert!(group.navigate_node(NodeId(2), "B.md".into(), PaneKind::EDITOR));

        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.active().unwrap().path.as_deref(), Some("B.md"));
        assert_eq!(group.back().unwrap().path, "A.md");
        assert_eq!(group.forward().unwrap().path, "B.md");
    }

    #[test]
    fn history_back_and_forward_follow_the_model() {
        let mut tab = Tab::empty(PaneKind::EDITOR);
        tab.open("A.md".into(), PaneKind::EDITOR, 4);
        tab.open("B.md".into(), PaneKind::EDITOR, 9);
        assert_eq!(tab.back().unwrap().path, "A.md");
        assert_eq!(tab.path.as_deref(), Some("A.md"));
        assert_eq!(tab.forward().unwrap().path, "B.md");
        assert_eq!(tab.path.as_deref(), Some("B.md"));
    }

    #[test]
    fn a_renamed_node_keeps_its_tab() {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group.open_node(NodeId(7), "A.md".into(), PaneKind::EDITOR);
        group.open_node(NodeId(7), "B.md".into(), PaneKind::EDITOR);
        assert_eq!(group.tabs.len(), 2);
        assert_eq!(group.active().unwrap().path.as_deref(), Some("B.md"));
        assert_eq!(group.active().unwrap().node, Some(NodeId(7)));
    }

    #[test]
    fn splitting_moves_the_new_group_into_the_layout() {
        let mut workspace = WorkspaceModel::new(PaneKind::EDITOR);
        let new = workspace
            .split(1, SplitDirection::Vertical, true)
            .expect("split");
        assert_eq!(workspace.active_group, new);
        let mut groups = Vec::new();
        workspace.layout.groups(&mut groups);
        assert_eq!(groups, vec![1, new]);
    }

    #[test]
    fn splitting_stops_at_the_workspace_group_limit() {
        let mut workspace = WorkspaceModel::new(PaneKind::EDITOR);
        while workspace.groups.len() < MAX_WORKSPACE_GROUPS {
            let group = workspace.active_group;
            assert!(workspace
                .split(group, SplitDirection::Vertical, true)
                .is_some());
        }
        let group = workspace.active_group;
        assert!(workspace
            .split(group, SplitDirection::Vertical, true)
            .is_none());
        assert_eq!(workspace.groups.len(), MAX_WORKSPACE_GROUPS);
    }
}
