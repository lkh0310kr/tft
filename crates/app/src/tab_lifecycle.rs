//! Host-neutral decisions and transitions for closing a tab or a group.

use crate::workspace::{
    tab_close_action_keeps, ClosedTab, ClosedTabHistory, Tab, TabCloseAction, TabGroup,
};
use crate::{PaneKind, RecentGroupOrder, WorkspaceModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseTabDecision {
    /// Tabs remain: reload the group's active document.
    Reload,
    /// The group lost its last tab: close the group (a popout or split).
    CloseGroup,
    /// The main area's only group keeps itself with an empty tab.
    KeepEmpty,
}

pub fn close_tab_decision(remaining: usize, group_count: usize, popout: bool) -> CloseTabDecision {
    if remaining > 0 {
        CloseTabDecision::Reload
    } else if popout || group_count > 1 {
        CloseTabDecision::CloseGroup
    } else {
        CloseTabDecision::KeepEmpty
    }
}

/// What a close request does with a pinned tab. The command unpins it
/// (observed behavior); a tab header's close button closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseTabRequest {
    Close,
    UnpinPinned,
}

/// The facts a host supplies that the tab strip cannot know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseTabFacts {
    /// Groups in the host's layout scope (Desktop counts main-window groups).
    pub group_count: usize,
    pub popout: bool,
    /// The mode a replacement empty tab gets.
    pub default_mode: PaneKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CloseTabOutcome {
    Closed {
        closed: Box<ClosedTab>,
        decision: CloseTabDecision,
    },
    PinToggled {
        pinned: bool,
    },
    Ignored,
}

/// Closes one tab, records it for undo, and applies the shared replacement
/// rule: the last tab of a split empties the strip so the host can close the
/// group, while the sole main group keeps an empty tab.
pub fn close_tab(
    group: &mut TabGroup,
    history: &mut ClosedTabHistory,
    index: usize,
    request: CloseTabRequest,
    tool: bool,
    facts: CloseTabFacts,
) -> CloseTabOutcome {
    let Some(tab) = group.tabs.get(index) else {
        return CloseTabOutcome::Ignored;
    };
    if request == CloseTabRequest::UnpinPinned && tab.pinned {
        let pinned = group.toggle_pin(index).unwrap_or(false);
        return CloseTabOutcome::PinToggled { pinned };
    }
    let Some(closed) = group.close_tab(index) else {
        return CloseTabOutcome::Ignored;
    };
    history.remember_tab(closed.index, closed.tab.clone(), tool);
    let decision = close_tab_decision(group.tabs.len(), facts.group_count, facts.popout);
    if decision != CloseTabDecision::Reload {
        group.tabs.push(Tab::empty(facts.default_mode));
        group.active_tab = 0;
    }
    CloseTabOutcome::Closed {
        closed: Box::new(closed),
        decision,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CloseTabsOutcome {
    pub closed: Vec<ClosedTab>,
    pub kept_active: bool,
    /// `Some` when the strip emptied: the host may need to close the group.
    pub decision: Option<CloseTabDecision>,
}

/// Closes every tab the tab menu's action rejects. `selected` is the tab the
/// menu was opened on; it stays active for Close others/after.
pub fn close_tabs(
    group: &mut TabGroup,
    history: &mut ClosedTabHistory,
    action: TabCloseAction,
    selected: usize,
    tool: impl Fn(&Tab) -> bool,
    facts: CloseTabFacts,
) -> CloseTabsOutcome {
    if action == TabCloseAction::All && !group.tabs.iter().any(|tab| tab.pinned) {
        return close_all_unpinned(group, history, tool, facts);
    }
    let prefer = match action {
        TabCloseAction::Others | TabCloseAction::After => Some(selected),
        TabCloseAction::All => None,
    };
    let outcome = group.close_tabs_keeping(
        |index, tab| tab_close_action_keeps(action, index, selected, tab),
        prefer,
    );
    remember_closed(history, &outcome.closed, &tool);
    CloseTabsOutcome {
        closed: outcome.closed,
        kept_active: outcome.kept_active,
        decision: None,
    }
}

/// Close all with no pinned tab: Desktop closes the tabs from the right and,
/// in a split or popout, closes the emptied group rather than leaving an
/// empty tab behind.
fn close_all_unpinned(
    group: &mut TabGroup,
    history: &mut ClosedTabHistory,
    tool: impl Fn(&Tab) -> bool,
    facts: CloseTabFacts,
) -> CloseTabsOutcome {
    let mut closed = Vec::new();
    while !group.tabs.is_empty() {
        let index = group.tabs.len() - 1;
        let Some(closed_tab) = group.close_tab(index) else {
            break;
        };
        history.remember_tab(
            closed_tab.index,
            closed_tab.tab.clone(),
            tool(&closed_tab.tab),
        );
        closed.push(closed_tab);
    }
    let decision = close_tab_decision(0, facts.group_count, facts.popout);
    if decision == CloseTabDecision::Reload {
        return CloseTabsOutcome {
            closed,
            kept_active: false,
            decision: Some(decision),
        };
    }
    group.tabs.push(Tab::empty(facts.default_mode));
    group.active_tab = 0;
    CloseTabsOutcome {
        closed,
        kept_active: false,
        decision: Some(decision),
    }
}

/// Records closed tabs in the order both hosts undo them: the first tab in
/// the strip is restored first.
pub fn remember_closed(
    history: &mut ClosedTabHistory,
    closed: &[ClosedTab],
    tool: &impl Fn(&Tab) -> bool,
) {
    for ClosedTab { index, tab } in closed.iter().rev() {
        history.remember_tab(*index, tab.clone(), tool(tab));
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct RestoredTab {
    pub index: usize,
    pub tab: Tab,
}

/// Restores the most recently closed tab at its old index in `group`.
pub fn undo_close(group: &mut TabGroup, history: &mut ClosedTabHistory) -> Option<RestoredTab> {
    let (index, tab) = history.take_last()?;
    let index = group.restore_closed(index, tab.clone());
    Some(RestoredTab { index, tab })
}

#[derive(Debug, Clone, PartialEq)]
pub struct CloseGroupOutcome {
    pub closed: Vec<ClosedTab>,
    /// The group the host should show now.
    pub active_group: u64,
    /// False when this was the last group and it kept an empty tab.
    pub removed: bool,
}

/// Closes a group: the last group drains to one empty tab, and a split's
/// tabs are closed and the most recently used survivor takes the keyboard.
pub fn close_group(
    model: &mut WorkspaceModel,
    history: &mut ClosedTabHistory,
    recent: &mut RecentGroupOrder,
    group: u64,
    remember: bool,
    default_mode: PaneKind,
    tool: impl Fn(&Tab) -> bool,
) -> Option<CloseGroupOutcome> {
    let was_active = model.active_group == group;
    if model.groups.len() <= 1 {
        let group_state = model.group_mut(group)?;
        let closed = group_state.drain_tabs();
        if remember {
            remember_closed(history, &closed, &tool);
        }
        group_state.tabs.push(Tab::empty(default_mode));
        group_state.active_tab = 0;
        return Some(CloseGroupOutcome {
            closed,
            active_group: group,
            removed: false,
        });
    }
    let closed = model.take_group(group)?;
    if remember {
        remember_closed(history, &closed, &tool);
    }
    recent.remove(group);
    if was_active {
        if let Some(active) = next_active_group(recent, |id| model.group(id).is_some()) {
            model.activate_group(active);
            recent.activate(active);
        }
    }
    Some(CloseGroupOutcome {
        closed,
        active_group: model.active_group,
        removed: true,
    })
}

/// The most recently used group among the ones that still exist.
pub fn next_active_group(recent: &RecentGroupOrder, exists: impl Fn(u64) -> bool) -> Option<u64> {
    recent.most_recent_matching(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(group_count: usize) -> CloseTabFacts {
        CloseTabFacts {
            group_count,
            popout: false,
            default_mode: PaneKind::EDITOR,
        }
    }

    fn strip(paths: &[&str]) -> TabGroup {
        let mut group = TabGroup::new(1, PaneKind::EDITOR);
        group.tabs = paths
            .iter()
            .map(|path| Tab::unloaded((*path).into(), PaneKind::EDITOR))
            .collect();
        group
    }

    #[test]
    fn the_last_tab_closes_a_split_but_keeps_the_sole_group() {
        assert_eq!(close_tab_decision(1, 1, false), CloseTabDecision::Reload);
        assert_eq!(
            close_tab_decision(0, 2, false),
            CloseTabDecision::CloseGroup
        );
        assert_eq!(close_tab_decision(0, 1, true), CloseTabDecision::CloseGroup);
        assert_eq!(close_tab_decision(0, 1, false), CloseTabDecision::KeepEmpty);
    }

    #[test]
    fn closing_the_last_tab_empties_a_split_and_keeps_an_empty_tab_alone() {
        let mut split = strip(&["A.md"]);
        let mut history = ClosedTabHistory::default();
        let outcome = close_tab(
            &mut split,
            &mut history,
            0,
            CloseTabRequest::Close,
            false,
            facts(2),
        );
        assert!(matches!(
            outcome,
            CloseTabOutcome::Closed {
                decision: CloseTabDecision::CloseGroup,
                ..
            }
        ));
        assert_eq!(split.tabs.len(), 1);
        assert_eq!(split.active_tab, 0);
        assert_eq!(history.take_last().map(|(index, _)| index), Some(0));

        let mut alone = strip(&["A.md"]);
        let mut history = ClosedTabHistory::default();
        let outcome = close_tab(
            &mut alone,
            &mut history,
            0,
            CloseTabRequest::Close,
            false,
            facts(1),
        );
        assert!(matches!(
            outcome,
            CloseTabOutcome::Closed {
                decision: CloseTabDecision::KeepEmpty,
                ..
            }
        ));
        assert_eq!(alone.tabs.len(), 1);
        assert_eq!(alone.tabs[0].path, None);
    }

    #[test]
    fn the_close_command_unpins_a_pinned_tab_without_closing_it() {
        let mut group = strip(&["A.md", "B.md"]);
        group.tabs[1].pinned = true;
        group.active_tab = 1;
        let mut history = ClosedTabHistory::default();
        let outcome = close_tab(
            &mut group,
            &mut history,
            1,
            CloseTabRequest::UnpinPinned,
            false,
            facts(1),
        );
        assert_eq!(outcome, CloseTabOutcome::PinToggled { pinned: false });
        assert_eq!(group.tabs.len(), 2);
        assert!(history.is_empty());
    }

    #[test]
    fn close_others_and_after_prefer_the_selected_tab() {
        let mut group = strip(&["A.md", "B.md", "C.md"]);
        group.active_tab = 0;
        let mut history = ClosedTabHistory::default();
        let outcome = close_tabs(
            &mut group,
            &mut history,
            TabCloseAction::Others,
            1,
            |_| false,
            facts(1),
        );
        assert_eq!(outcome.closed.len(), 2);
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.active_tab, 0);
        assert_eq!(group.tabs[0].path.as_deref(), Some("B.md"));

        let mut group = strip(&["A.md", "B.md", "C.md"]);
        group.active_tab = 0;
        let mut history = ClosedTabHistory::default();
        let outcome = close_tabs(
            &mut group,
            &mut history,
            TabCloseAction::After,
            0,
            |_| false,
            facts(1),
        );
        assert_eq!(outcome.closed.len(), 2);
        assert_eq!(group.tabs[0].path.as_deref(), Some("A.md"));
    }

    #[test]
    fn close_all_keeps_pinned_tabs_and_closes_an_unpinned_split_group() {
        let mut group = strip(&["A.md", "B.md"]);
        group.tabs[0].pinned = true;
        let mut history = ClosedTabHistory::default();
        let outcome = close_tabs(
            &mut group,
            &mut history,
            TabCloseAction::All,
            0,
            |_| false,
            facts(2),
        );
        assert_eq!(outcome.closed.len(), 1);
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.tabs[0].path.as_deref(), Some("A.md"));
        assert_eq!(outcome.decision, None);

        let mut group = strip(&["A.md", "B.md"]);
        let mut history = ClosedTabHistory::default();
        let outcome = close_tabs(
            &mut group,
            &mut history,
            TabCloseAction::All,
            0,
            |_| false,
            facts(2),
        );
        assert_eq!(outcome.closed.len(), 2);
        assert_eq!(outcome.decision, Some(CloseTabDecision::CloseGroup));
        assert_eq!(group.tabs.len(), 1);
        assert_eq!(group.tabs[0].path, None);
    }

    #[test]
    fn undo_restores_the_first_closed_tab_at_its_old_index() {
        let mut group = strip(&["A.md", "B.md", "C.md"]);
        let mut history = ClosedTabHistory::default();
        close_tabs(
            &mut group,
            &mut history,
            TabCloseAction::Others,
            1,
            |_| false,
            facts(1),
        );
        assert_eq!(group.tabs.len(), 1);
        let restored = undo_close(&mut group, &mut history).unwrap();
        assert_eq!(restored.index, 0);
        assert_eq!(restored.tab.path.as_deref(), Some("A.md"));
        assert_eq!(group.tabs.len(), 2);
        assert_eq!(group.tabs[0].path.as_deref(), Some("A.md"));
        assert_eq!(group.active_tab, 0);
    }

    #[test]
    fn closing_the_last_group_keeps_one_empty_tab() {
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        model.group_mut(1).unwrap().tabs = strip(&["A.md", "B.md"]).tabs;
        let mut history = ClosedTabHistory::default();
        let mut recent = RecentGroupOrder::new([1]);

        let outcome = close_group(
            &mut model,
            &mut history,
            &mut recent,
            1,
            true,
            PaneKind::EDITOR,
            |_| false,
        )
        .unwrap();

        assert!(!outcome.removed);
        assert_eq!(outcome.active_group, 1);
        assert_eq!(outcome.closed.len(), 2);
        assert_eq!(model.group(1).unwrap().tabs.len(), 1);
        assert_eq!(model.group(1).unwrap().tabs[0].path, None);
        assert_eq!(history.take_last().map(|(index, _)| index), Some(0));
    }

    #[test]
    fn closing_a_split_group_returns_to_the_most_recent_survivor() {
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        let first = model.active_group;
        let second = model
            .split(first, crate::SplitDirection::Vertical, true)
            .unwrap();
        model.group_mut(first).unwrap().tabs = strip(&["A.md"]).tabs;
        model.group_mut(second).unwrap().tabs = strip(&["B.md"]).tabs;
        let mut history = ClosedTabHistory::default();
        let mut recent = RecentGroupOrder::new([second, first]);

        let outcome = close_group(
            &mut model,
            &mut history,
            &mut recent,
            second,
            true,
            PaneKind::EDITOR,
            |_| false,
        )
        .unwrap();

        assert!(outcome.removed);
        assert_eq!(outcome.active_group, first);
        assert_eq!(model.active_group, first);
        assert_eq!(outcome.closed.len(), 1);
        assert_eq!(model.group(second), None);
        assert_eq!(
            history.take_last().map(|(_, tab)| tab.path),
            Some(Some("B.md".into()))
        );
    }
}
