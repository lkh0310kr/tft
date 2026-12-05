//! The tab header's context-menu rows. Hosts declare which platform actions
//! they support and append their own system rows; labels, order and enabled
//! conditions are shared.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabMenuSection {
    Close,
    Pane,
    Open,
    Find,
    Action,
    Unsectioned,
    System,
    Danger,
}

impl TabMenuSection {
    pub fn level(self) -> usize {
        match self {
            Self::Close => 0,
            Self::Pane => 1,
            Self::Open => 2,
            Self::Find => 3,
            Self::Action => 4,
            Self::Unsectioned => 5,
            Self::System => 6,
            Self::Danger => 7,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabMenuAction {
    Close,
    CloseOthers,
    CloseAfter,
    CloseAll,
    TogglePin,
    Duplicate,
    MoveToNewWindow,
    SplitRight,
    SplitDown,
    OpenInNewWindow,
    Rename,
    MoveFile,
    Find,
    Replace,
    AddFileProperty,
    CopyPath,
    OpenInDefaultApp,
    ShowInSystemExplorer,
    OpenInDrive,
    RevealInNavigation,
    DeleteFile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabMenuSupport {
    pub split: bool,
    pub open_in_new_window: bool,
    pub duplicate: bool,
    pub move_to_window: bool,
    pub find_replace: bool,
    pub add_property: bool,
    pub copy_path: bool,
    pub system_apps: bool,
    pub drive: bool,
    pub reveal: bool,
    pub delete: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct TabMenuContext<'a> {
    pub path: Option<&'a str>,
    pub index: usize,
    pub tabs: usize,
    pub pinned: bool,
    pub active: bool,
    pub is_file: bool,
    pub is_markdown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TabMenuItem {
    pub label: &'static str,
    pub icon: &'static str,
    pub section: TabMenuSection,
    pub action: TabMenuAction,
    pub checked: bool,
    pub disabled: bool,
}

pub fn tab_menu_items(context: TabMenuContext<'_>, support: TabMenuSupport) -> Vec<TabMenuItem> {
    use TabMenuAction as A;
    use TabMenuSection as S;
    let mut out = Vec::new();
    let mut row = |label, icon, section, action, checked| {
        out.push(TabMenuItem {
            label,
            icon,
            section,
            action,
            checked,
            disabled: false,
        });
    };
    row("Close", "x", S::Close, A::Close, false);
    if crate::workspace::tab_close_action_available(
        crate::workspace::TabCloseAction::Others,
        context.tabs,
        context.index,
    ) {
        row("Close others", "x", S::Close, A::CloseOthers, false);
        if crate::workspace::tab_close_action_available(
            crate::workspace::TabCloseAction::After,
            context.tabs,
            context.index,
        ) {
            row("Close tabs after", "x", S::Close, A::CloseAfter, false);
        }
        row("Close all", "x", S::Close, A::CloseAll, false);
    }
    row(
        if context.pinned { "Unpin" } else { "Pin" },
        "pin",
        S::Pane,
        A::TogglePin,
        context.pinned,
    );
    if support.duplicate {
        row("Duplicate", "copy", S::Pane, A::Duplicate, false);
    }
    if support.move_to_window {
        row(
            "Move to new window",
            "picture-in-picture",
            S::Open,
            A::MoveToNewWindow,
            false,
        );
    }
    if !context.active {
        return out;
    }
    if support.split {
        row(
            "Split right",
            "separator-vertical",
            S::Open,
            A::SplitRight,
            false,
        );
        row(
            "Split down",
            "separator-horizontal",
            S::Open,
            A::SplitDown,
            false,
        );
    }
    if context.path.is_none() {
        return out;
    }
    if support.open_in_new_window {
        row(
            "Open in new window",
            "picture-in-picture-2",
            S::Open,
            A::OpenInNewWindow,
            false,
        );
    }
    row("Rename...", "pen-line", S::Action, A::Rename, false);
    row(
        "Move file to...",
        "folder-tree",
        S::Action,
        A::MoveFile,
        false,
    );
    if context.is_markdown && support.add_property {
        row(
            "Add file property",
            "circle-plus",
            S::Action,
            A::AddFileProperty,
            false,
        );
    }
    if context.is_markdown && support.find_replace {
        row("Find...", "file-search", S::Find, A::Find, false);
        row("Replace...", "file-search", S::Find, A::Replace, false);
    }
    if support.copy_path {
        row("Copy path", "clipboard", S::Unsectioned, A::CopyPath, false);
    }
    if support.system_apps && context.is_file {
        row(
            "Open in default app",
            "arrow-up-right",
            S::System,
            A::OpenInDefaultApp,
            false,
        );
        row(
            "Show in system explorer",
            "arrow-up-right",
            S::System,
            A::ShowInSystemExplorer,
            false,
        );
    }
    if support.drive && context.is_file {
        row(
            "Open in Google Drive",
            "external-link",
            S::System,
            A::OpenInDrive,
            false,
        );
    }
    if support.reveal {
        row(
            "Reveal file in navigation",
            "folder-open",
            S::System,
            A::RevealInNavigation,
            false,
        );
    }
    if support.delete {
        row("Delete file", "trash-2", S::Danger, A::DeleteFile, false);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(active: bool) -> TabMenuContext<'static> {
        TabMenuContext {
            path: Some("A.md"),
            index: 0,
            tabs: 2,
            pinned: false,
            active,
            is_file: true,
            is_markdown: true,
        }
    }

    #[test]
    fn an_inactive_tab_keeps_only_close_pin_and_window_rows() {
        let rows = tab_menu_items(
            context(false),
            TabMenuSupport {
                split: true,
                open_in_new_window: true,
                duplicate: true,
                move_to_window: true,
                find_replace: true,
                add_property: true,
                copy_path: true,
                system_apps: true,
                drive: false,
                reveal: true,
                delete: true,
            },
        );
        assert!(rows.iter().all(|row| !matches!(
            row.action,
            TabMenuAction::SplitRight
                | TabMenuAction::Rename
                | TabMenuAction::Find
                | TabMenuAction::DeleteFile
        )));
        assert!(rows
            .iter()
            .any(|row| row.action == TabMenuAction::Duplicate));
    }

    #[test]
    fn an_active_markdown_tab_gets_the_file_rows() {
        let rows = tab_menu_items(
            context(true),
            TabMenuSupport {
                split: true,
                open_in_new_window: true,
                duplicate: true,
                move_to_window: true,
                find_replace: true,
                add_property: true,
                copy_path: true,
                system_apps: true,
                drive: false,
                reveal: true,
                delete: true,
            },
        );
        for action in [
            TabMenuAction::SplitRight,
            TabMenuAction::Rename,
            TabMenuAction::Find,
            TabMenuAction::Replace,
            TabMenuAction::AddFileProperty,
            TabMenuAction::CopyPath,
            TabMenuAction::DeleteFile,
        ] {
            assert!(rows.iter().any(|row| row.action == action), "{action:?}");
        }
    }
}
