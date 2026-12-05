//! Host-neutral decisions for closing a tab or a group.

use crate::RecentGroupOrder;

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

/// The most recently used group among the ones that still exist.
pub fn next_active_group(recent: &RecentGroupOrder, exists: impl Fn(u64) -> bool) -> Option<u64> {
    recent.most_recent_matching(exists)
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
