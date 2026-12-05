//! The editor context menu's shared rows. Hosts append their own system
//! rows (Desktop's explorer entry, Web's Drive entry) and decide what a
//! click does.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorMenuAction {
    OpenInNewTab,
    OpenToRight,
    OpenInNewWindow,
    AddLink,
    AddExternalLink,
    SearchSelection,
    Cut,
    Copy,
    Paste,
    PastePlain,
    SelectAll,
    CopyPath,
    Rename,
    Move,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorMenuSection {
    Open,
    SelectionLink,
    Selection,
    Clipboard,
    Unsectioned,
    Action,
}

impl EditorMenuSection {
    /// Web draws sections as a numeric level; the values preserve its
    /// existing separators.
    pub fn level(self) -> usize {
        match self {
            Self::Open => 0,
            Self::SelectionLink => 1,
            Self::Selection => 2,
            Self::Clipboard => 3,
            Self::Unsectioned => 4,
            Self::Action => 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorMenuItem {
    pub label: String,
    pub icon: &'static str,
    pub section: EditorMenuSection,
    pub action: EditorMenuAction,
    pub disabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorMenuSupport {
    pub editor: bool,
    pub open_in_new_window: bool,
    pub split: bool,
    pub paste_plain: bool,
}

/// The editor's stable rows for a click. `on_link` is a click on a link;
/// `selection` is the clicked text, quoted in the search row.
pub fn editor_menu_items(
    selection: &str,
    selected: bool,
    on_link: bool,
    support: EditorMenuSupport,
) -> Vec<EditorMenuItem> {
    use EditorMenuAction as A;
    use EditorMenuSection as S;
    let mut out = Vec::new();
    let mut row = |label: String, icon, section, action, disabled| {
        out.push(EditorMenuItem {
            label,
            icon,
            section,
            action,
            disabled,
        });
    };
    if on_link {
        row(
            "Open in new tab".into(),
            "file-plus",
            S::Open,
            A::OpenInNewTab,
            false,
        );
        row(
            "Open to the right".into(),
            "separator-vertical",
            S::Open,
            A::OpenToRight,
            !support.split,
        );
        if support.open_in_new_window {
            row(
                "Open in new window".into(),
                "picture-in-picture-2",
                S::Open,
                A::OpenInNewWindow,
                false,
            );
        }
    }
    if support.editor {
        row(
            "Add link".into(),
            "link",
            S::SelectionLink,
            A::AddLink,
            false,
        );
        row(
            "Add external link".into(),
            "external-link",
            S::SelectionLink,
            A::AddExternalLink,
            false,
        );
        if !selection.is_empty() {
            row(
                format!("Search for \u{201c}{selection}\u{201d}"),
                "search",
                S::Selection,
                A::SearchSelection,
                false,
            );
        }
        for (label, icon, action, needs_selection) in [
            ("Cut", "scissors", A::Cut, true),
            ("Copy", "copy", A::Copy, true),
            ("Paste", "clipboard-check", A::Paste, false),
            (
                "Paste as plain text",
                "clipboard-type",
                A::PastePlain,
                false,
            ),
            ("Select all", "square-dashed", A::SelectAll, false),
        ] {
            row(
                label.into(),
                icon,
                S::Clipboard,
                action,
                needs_selection && !selected,
            );
        }
    }
    if on_link {
        row(
            "Copy path".into(),
            "clipboard",
            S::Unsectioned,
            A::CopyPath,
            false,
        );
        row("Rename...".into(), "pen-line", S::Action, A::Rename, false);
        row(
            "Move file to...".into(),
            "folder-tree",
            S::Action,
            A::Move,
            false,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_click_has_no_link_rows_and_disables_selection_rows() {
        let rows = editor_menu_items(
            "",
            false,
            false,
            EditorMenuSupport {
                editor: true,
                open_in_new_window: true,
                split: true,
                paste_plain: true,
            },
        );
        assert!(rows.iter().all(|row| !matches!(
            row.action,
            EditorMenuAction::OpenInNewTab
                | EditorMenuAction::CopyPath
                | EditorMenuAction::Rename
                | EditorMenuAction::Move
        )));
        assert!(rows
            .iter()
            .find(|row| row.action == EditorMenuAction::Cut)
            .is_some_and(|row| row.disabled));
        assert!(rows
            .iter()
            .find(|row| row.action == EditorMenuAction::SearchSelection)
            .is_none());
    }

    #[test]
    fn a_link_click_on_text_keeps_the_open_rows_in_order() {
        let rows = editor_menu_items(
            "needle",
            true,
            true,
            EditorMenuSupport {
                editor: true,
                open_in_new_window: true,
                split: false,
                paste_plain: true,
            },
        );
        assert_eq!(rows[0].action, EditorMenuAction::OpenInNewTab);
        assert_eq!(rows[1].action, EditorMenuAction::OpenToRight);
        assert!(rows[1].disabled);
        assert_eq!(rows[2].action, EditorMenuAction::OpenInNewWindow);
        assert!(rows
            .iter()
            .any(|row| row.action == EditorMenuAction::SearchSelection));
        assert!(rows
            .iter()
            .any(|row| row.action == EditorMenuAction::CopyPath));
    }
}
