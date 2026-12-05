//! The single owner of a host's workspace state. Hosts keep GPUI entities and
//! platform handles; tab/model/UI state lives here.

use crate::quick_switcher::QuickSwitcherState;
use crate::settings_ui::SettingsState;
use crate::{ClosedTabHistory, PaneKind, RecentGroupOrder, WorkspaceModel};

pub struct WorkspaceState {
    pub model: WorkspaceModel,
    pub closed_tabs: ClosedTabHistory,
    pub recent_groups: RecentGroupOrder,
    pub switcher: QuickSwitcherState,
    pub settings: SettingsState,
}

impl WorkspaceState {
    pub fn new(model: WorkspaceModel, recent_groups: RecentGroupOrder) -> Self {
        Self {
            model,
            closed_tabs: ClosedTabHistory::default(),
            recent_groups,
            switcher: QuickSwitcherState::default(),
            settings: SettingsState::default(),
        }
    }

    pub fn empty(mode: PaneKind) -> Self {
        let model = WorkspaceModel::new(mode);
        let recent = RecentGroupOrder::new(
            std::iter::once(model.active_group).chain(
                model
                    .groups
                    .iter()
                    .map(|group| group.id)
                    .filter(|id| *id != model.active_group),
            ),
        );
        Self::new(model, recent)
    }
}
