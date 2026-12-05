//! Workspace intents and the effects a host executes. State transitions live
//! here; GPUI entities, document loading, focus and persistence are effects.

use crate::workspace_state::WorkspaceState;
use crate::{PaneKind, WorkspaceModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceIntent {
    NewTab(PaneKind),
    ActivateTab(usize),
    NextTab,
    PreviousTab,
    GotoTab(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceEffect {
    /// The group's active document/view must be synchronized.
    SyncGroup(u64),
    /// The host should move the keyboard to the active tab's view.
    FocusActiveTab,
    Notify,
    PublishState,
    EmitState,
}

/// Applies a tab-navigation intent and returns the host effects it needs.
pub fn apply(state: &mut WorkspaceState, intent: WorkspaceIntent) -> Vec<WorkspaceEffect> {
    let model = &mut state.model;
    let group = model.active_group;
    let changed = match intent {
        WorkspaceIntent::NewTab(mode) => model.new_tab(mode).is_some(),
        WorkspaceIntent::ActivateTab(index) => activate(model, group, index),
        WorkspaceIntent::NextTab | WorkspaceIntent::PreviousTab => {
            let forward = intent == WorkspaceIntent::NextTab;
            let next = model.group(group).and_then(|group| {
                crate::cycle_tab_index(group.active_tab, group.tabs.len(), forward)
            });
            next.is_some_and(|index| activate(model, group, index))
        }
        WorkspaceIntent::GotoTab(index) => activate(model, group, index),
    };
    if !changed {
        return Vec::new();
    }
    vec![
        WorkspaceEffect::SyncGroup(group),
        WorkspaceEffect::FocusActiveTab,
        WorkspaceEffect::Notify,
        WorkspaceEffect::PublishState,
        WorkspaceEffect::EmitState,
    ]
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

    #[test]
    fn activating_a_tab_returns_sync_focus_and_shell_effects() {
        let mut state = state();
        let effects = apply(&mut state, WorkspaceIntent::ActivateTab(1));
        assert_eq!(state.model.active().unwrap().active_tab, 1);
        assert!(effects.contains(&WorkspaceEffect::SyncGroup(1)));
        assert!(effects.contains(&WorkspaceEffect::FocusActiveTab));
    }

    #[test]
    fn a_noop_intent_returns_no_effects() {
        let mut state = state();
        assert!(apply(&mut state, WorkspaceIntent::ActivateTab(0)).is_empty());
        assert!(apply(&mut state, WorkspaceIntent::GotoTab(9)).is_empty());
    }
}
