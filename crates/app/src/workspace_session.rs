//! Workspace intents and the effects a host executes. State transitions live
//! here; GPUI entities, document loading, focus and persistence are effects.

use crate::tab_lifecycle::{
    self, CloseTabDecision, CloseTabFacts, CloseTabOutcome, CloseTabRequest,
};
use crate::workspace::{ClosedTab, Tab, TabCloseAction};
use crate::workspace_state::WorkspaceState;
use crate::{PaneKind, WorkspaceModel};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceIntent {
    NewTab(PaneKind),
    ActivateTab(usize),
    NextTab,
    PreviousTab,
    GotoTab(usize),
    /// `unpin_pinned` is the command rule: closing a pinned tab unpins it
    /// instead. A tab header's close button passes false.
    CloseTab {
        index: usize,
        unpin_pinned: bool,
        tool: bool,
    },
    CloseTabs {
        action: TabCloseAction,
        selected: usize,
        /// Tab ids whose pane kind is a tool surface (restorable when empty).
        tools: Vec<u64>,
    },
    TogglePin(usize),
    UndoClose,
    ActivateGroup(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum WorkspaceEffect {
    /// The active group's document view must be synchronized.
    SyncGroup(u64),
    /// The host should load a group's views, not just its active tab.
    LoadGroup(u64),
    /// The host should move the keyboard to the active tab's view.
    FocusActiveTab,
    /// A tab left the model; the host closes its panes, terminal or browser.
    TabClosed {
        tab: Box<Tab>,
        index: usize,
    },
    TabsClosed(Vec<ClosedTab>),
    /// The core emptied a split or popout group; the host closes its views
    /// and takes it out of the window layout.
    CloseEmptyGroup(u64),
    Notify,
    PublishState,
    EmitState,
}

/// Facts a host supplies that the workspace model cannot know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceFacts {
    /// Groups in the host's layout scope (Desktop counts main-window groups).
    pub group_count: usize,
    pub popout: bool,
    pub default_mode: PaneKind,
}

impl WorkspaceFacts {
    fn close(self) -> CloseTabFacts {
        CloseTabFacts {
            group_count: self.group_count,
            popout: self.popout,
            default_mode: self.default_mode,
        }
    }
}

fn shell_effects() -> Vec<WorkspaceEffect> {
    vec![
        WorkspaceEffect::Notify,
        WorkspaceEffect::PublishState,
        WorkspaceEffect::EmitState,
    ]
}

/// Applies an intent and returns the host effects it needs.
pub fn apply(
    state: &mut WorkspaceState,
    intent: WorkspaceIntent,
    facts: WorkspaceFacts,
) -> Vec<WorkspaceEffect> {
    match intent {
        WorkspaceIntent::NewTab(mode) => {
            let group = state.model.active_group;
            if state.model.new_tab(mode).is_none() {
                return Vec::new();
            }
            shown_group(group)
        }
        WorkspaceIntent::ActivateTab(index) => {
            let group = state.model.active_group;
            if !activate(&mut state.model, group, index) {
                return Vec::new();
            }
            shown_group(group)
        }
        WorkspaceIntent::NextTab | WorkspaceIntent::PreviousTab => {
            let group = state.model.active_group;
            let forward = matches!(intent, WorkspaceIntent::NextTab);
            let next = state.model.group(group).and_then(|group| {
                crate::cycle_tab_index(group.active_tab, group.tabs.len(), forward)
            });
            if !next.is_some_and(|index| activate(&mut state.model, group, index)) {
                return Vec::new();
            }
            shown_group(group)
        }
        WorkspaceIntent::GotoTab(index) => {
            let group = state.model.active_group;
            if !activate(&mut state.model, group, index) {
                return Vec::new();
            }
            shown_group(group)
        }
        WorkspaceIntent::CloseTab {
            index,
            unpin_pinned,
            tool,
        } => close_tab(state, index, unpin_pinned, tool, facts),
        WorkspaceIntent::CloseTabs {
            action,
            selected,
            tools,
        } => close_tabs(state, action, selected, tools, facts),
        WorkspaceIntent::TogglePin(index) => {
            let group = state.model.active_group;
            if state.model.toggle_tab_pin(group, index).is_none() {
                return Vec::new();
            }
            shell_effects()
        }
        WorkspaceIntent::UndoClose => {
            let group = state.model.active_group;
            let WorkspaceState {
                model, closed_tabs, ..
            } = state;
            let Some(group_state) = model.group_mut(group) else {
                return Vec::new();
            };
            if tab_lifecycle::undo_close(group_state, closed_tabs).is_none() {
                return Vec::new();
            }
            shown_group(group)
        }
        WorkspaceIntent::ActivateGroup(id) => {
            if state.model.active_group == id || !state.model.activate_group(id) {
                return Vec::new();
            }
            state.recent_groups.activate(id);
            let mut effects = vec![
                WorkspaceEffect::LoadGroup(id),
                WorkspaceEffect::FocusActiveTab,
            ];
            effects.extend(shell_effects());
            effects
        }
    }
}

fn close_tab(
    state: &mut WorkspaceState,
    index: usize,
    unpin_pinned: bool,
    tool: bool,
    facts: WorkspaceFacts,
) -> Vec<WorkspaceEffect> {
    let group = state.model.active_group;
    let was_active = state
        .model
        .group(group)
        .is_some_and(|group| group.active_tab == index);
    let WorkspaceState {
        model, closed_tabs, ..
    } = state;
    let Some(group_state) = model.group_mut(group) else {
        return Vec::new();
    };
    let request = if unpin_pinned {
        CloseTabRequest::UnpinPinned
    } else {
        CloseTabRequest::Close
    };
    match tab_lifecycle::close_tab(
        group_state,
        closed_tabs,
        index,
        request,
        tool,
        facts.close(),
    ) {
        CloseTabOutcome::Ignored => Vec::new(),
        CloseTabOutcome::PinToggled { .. } => shell_effects(),
        CloseTabOutcome::Closed { closed, decision } => {
            let closed = *closed;
            let mut effects = vec![WorkspaceEffect::TabClosed {
                index: closed.index,
                tab: Box::new(closed.tab),
            }];
            if decision == CloseTabDecision::CloseGroup {
                effects.push(WorkspaceEffect::CloseEmptyGroup(group));
                return effects;
            }
            if was_active {
                effects.push(WorkspaceEffect::SyncGroup(group));
                effects.push(WorkspaceEffect::FocusActiveTab);
            }
            effects.extend(shell_effects());
            effects
        }
    }
}

fn close_tabs(
    state: &mut WorkspaceState,
    action: TabCloseAction,
    selected: usize,
    tools: Vec<u64>,
    facts: WorkspaceFacts,
) -> Vec<WorkspaceEffect> {
    let group = state.model.active_group;
    let tools = tools.into_iter().collect::<HashSet<_>>();
    let WorkspaceState {
        model, closed_tabs, ..
    } = state;
    let Some(group_state) = model.group_mut(group) else {
        return Vec::new();
    };
    let outcome = tab_lifecycle::close_tabs(
        group_state,
        closed_tabs,
        action,
        selected,
        |tab| tools.contains(&tab.id),
        facts.close(),
    );
    if outcome.closed.is_empty() {
        return Vec::new();
    }
    let mut effects = vec![WorkspaceEffect::TabsClosed(outcome.closed)];
    if outcome.decision == Some(CloseTabDecision::CloseGroup) {
        effects.push(WorkspaceEffect::CloseEmptyGroup(group));
        return effects;
    }
    if !outcome.kept_active {
        effects.push(WorkspaceEffect::SyncGroup(group));
        effects.push(WorkspaceEffect::FocusActiveTab);
    }
    effects.extend(shell_effects());
    effects
}

fn shown_group(group: u64) -> Vec<WorkspaceEffect> {
    let mut effects = vec![
        WorkspaceEffect::SyncGroup(group),
        WorkspaceEffect::FocusActiveTab,
    ];
    effects.extend(shell_effects());
    effects
}

fn activate(model: &mut WorkspaceModel, group: u64, index: usize) -> bool {
    let current = model.group(group).map(|group| group.active_tab);
    current != Some(index) && model.activate_tab(group, index)
}

/// The active group's current tab index, for commands that name a tab.
pub fn active_index(model: &WorkspaceModel) -> Option<usize> {
    model.active().map(|group| group.active_tab)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{RecentGroupOrder, Tab};

    fn state() -> WorkspaceState {
        let mut model = WorkspaceModel::new(PaneKind::EDITOR);
        model
            .group_mut(1)
            .unwrap()
            .tabs
            .push(Tab::unloaded("B.md".into(), PaneKind::EDITOR));
        let recent = RecentGroupOrder::new([1]);
        WorkspaceState::new(model, recent)
    }

    fn facts() -> WorkspaceFacts {
        WorkspaceFacts {
            group_count: 1,
            popout: false,
            default_mode: PaneKind::EDITOR,
        }
    }

    #[test]
    fn activating_a_tab_returns_sync_focus_and_shell_effects() {
        let mut state = state();
        let effects = apply(&mut state, WorkspaceIntent::ActivateTab(1), facts());
        assert_eq!(state.model.active().unwrap().active_tab, 1);
        assert!(effects.contains(&WorkspaceEffect::SyncGroup(1)));
        assert!(effects.contains(&WorkspaceEffect::FocusActiveTab));
    }

    #[test]
    fn a_noop_intent_returns_no_effects() {
        let mut state = state();
        assert!(apply(&mut state, WorkspaceIntent::ActivateTab(0), facts()).is_empty());
        assert!(apply(&mut state, WorkspaceIntent::GotoTab(9), facts()).is_empty());
    }

    #[test]
    fn closing_the_last_tab_asks_the_host_to_close_the_group() {
        let mut state = WorkspaceState::empty(PaneKind::EDITOR);
        let effects = apply(
            &mut state,
            WorkspaceIntent::CloseTab {
                index: 0,
                unpin_pinned: false,
                tool: false,
            },
            WorkspaceFacts {
                group_count: 2,
                ..facts()
            },
        );
        assert!(effects.contains(&WorkspaceEffect::CloseEmptyGroup(1)));
        assert!(effects
            .iter()
            .any(|effect| matches!(effect, WorkspaceEffect::TabClosed { .. })));
    }

    #[test]
    fn closing_a_background_tab_does_not_reload_the_active_view() {
        let mut state = state();
        state.model.active_mut().unwrap().active_tab = 0;
        let effects = apply(
            &mut state,
            WorkspaceIntent::CloseTab {
                index: 1,
                unpin_pinned: false,
                tool: false,
            },
            facts(),
        );
        assert!(!effects.contains(&WorkspaceEffect::SyncGroup(1)));
        assert!(effects.contains(&WorkspaceEffect::Notify));
    }

    #[test]
    fn the_close_command_unpins_instead_of_closing() {
        let mut state = state();
        state.model.active_mut().unwrap().tabs[1].pinned = true;
        state.model.active_mut().unwrap().active_tab = 1;
        let effects = apply(
            &mut state,
            WorkspaceIntent::CloseTab {
                index: 1,
                unpin_pinned: true,
                tool: false,
            },
            facts(),
        );
        assert_eq!(state.model.active().unwrap().tabs.len(), 2);
        assert!(!effects
            .iter()
            .any(|effect| matches!(effect, WorkspaceEffect::TabClosed { .. })));
    }

    #[test]
    fn undo_restores_the_tab_and_asks_for_a_sync() {
        let mut state = state();
        apply(
            &mut state,
            WorkspaceIntent::CloseTab {
                index: 1,
                unpin_pinned: false,
                tool: false,
            },
            facts(),
        );
        let effects = apply(&mut state, WorkspaceIntent::UndoClose, facts());
        assert!(effects.contains(&WorkspaceEffect::SyncGroup(1)));
        assert_eq!(state.model.active().unwrap().tabs.len(), 2);
    }
}
