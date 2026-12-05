use super::*;

impl WebWorkspace {
    pub(super) fn focus_editor(&self, window: &mut Window, cx: &mut App) {
        let focus = self.active_editor().read(cx).focus_handle_ref().clone();
        window.focus(&focus, cx);
    }

    /// Puts the keyboard on the view the active tab paints, not on the editor
    /// hidden behind a graph, PDF or search tab.
    pub(super) fn focus_active_tab(&self, window: &mut Window, cx: &mut App) {
        let Some(tab) = self.model.active().and_then(|group| group.active()) else {
            return;
        };
        match tft_app::workspace::tab_focus(tab) {
            tft_app::TabFocus::Editor => self.focus_editor(window, cx),
            tft_app::TabFocus::View(PaneKind::SEARCH) => {
                let focus = self.search_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }
            tft_app::TabFocus::View(PaneKind::GRAPH) => {
                let group = self.model.active_group;
                let focus = if self.radial_tree_active.contains(&group) {
                    self.radial_trees
                        .get(&group)
                        .map(|tree| tree.view.read(cx).focus_handle())
                } else {
                    self.group_views
                        .get(&group)
                        .map(|views| views.graph.read(cx).focus_handle(cx))
                };
                if let Some(focus) = focus {
                    window.focus(&focus, cx);
                } else {
                    self.focus_editor(window, cx);
                }
            }
            tft_app::TabFocus::View(PaneKind::PDF) => {
                let view = self
                    .group_views
                    .get(&self.model.active_group)
                    .map(|views| views.pdf.clone());
                if let Some(view) = view {
                    let focus = view.read(cx).focus_handle(cx);
                    window.focus(&focus, cx);
                } else {
                    self.focus_editor(window, cx);
                }
            }
            // A canvas is painted without a focusable view entity; the
            // editor remains the host's keyboard target there.
            tft_app::TabFocus::View(_) => self.focus_editor(window, cx),
        }
    }

    pub(super) fn tree_focus_index(&self) -> Option<usize> {
        let key = self.tree_focused_key.as_deref()?;
        self.tree.rows().position(|row| row.key == key)
    }
}
