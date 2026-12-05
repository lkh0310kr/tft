//! Shared rows and availability for the Files tree context menu.

use crate::file_actions::FileActionSupport;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTreeMenuSection {
    Create,
    Open,
    Organize,
    Path,
    System,
    Danger,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileTreeMenuAction {
    NewFile,
    NewFolder,
    NewCanvas,
    NewGraph,
    OpenInNewTab,
    OpenToRight,
    OpenInNewWindow,
    Duplicate,
    Move,
    SearchInFolder,
    CopyAbsolutePath,
    CopyRelativePath,
    OpenInDefaultApp,
    RevealInSystemExplorer,
    Rename,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileTreeMenuItem {
    pub label: &'static str,
    /// The icon hosts that draw icons use for this row.
    pub icon: &'static str,
    pub section: FileTreeMenuSection,
    pub action: FileTreeMenuAction,
    pub enabled: bool,
}

/// One separator wherever the section changes, and two above
/// [`FileTreeMenuSection::Danger`] for the empty section Obsidian puts there.
/// That second separator belongs to the model, not the screen: Obsidian emits
/// both but draws only the first (`display: none`), so hosts draw
/// `separators_above(..).min(1)`.
pub fn separators_above(
    previous: Option<FileTreeMenuSection>,
    section: FileTreeMenuSection,
) -> usize {
    match previous {
        None => 0,
        Some(previous) if previous == section => 0,
        Some(_) if section == FileTreeMenuSection::Danger => 2,
        Some(_) => 1,
    }
}

/// The Files tree uses one ordered menu for files, folders, and blank space.
/// File creation acts in the parent folder, so it is available on every target.
///
/// `reveal_label` names the host's "show in the OS file manager" row. Pass
/// `None` when the host has no such place to reveal a file (Web), so the row
/// is left out instead of drawn dead.
pub fn file_tree_menu_items(
    is_file: bool,
    is_folder: bool,
    reveal_label: Option<&'static str>,
) -> Vec<FileTreeMenuItem> {
    file_tree_menu_items_with_support(is_file, is_folder, reveal_label, FileActionSupport::ALL)
}

/// [`file_tree_menu_items`] for a host that cannot perform every folder
/// action. Files always get rename, move and duplicate; a folder gets the
/// ones `support` allows.
pub fn file_tree_menu_items_with_support(
    is_file: bool,
    is_folder: bool,
    reveal_label: Option<&'static str>,
    support: FileActionSupport,
) -> Vec<FileTreeMenuItem> {
    use FileTreeMenuAction as A;
    use FileTreeMenuSection as S;
    let has_path = is_file || is_folder;
    let can_duplicate = is_file || (is_folder && support.folder_duplicate);
    let can_move = is_file || (is_folder && support.folder_move);
    let can_rename = is_file || (is_folder && support.folder_rename);
    let mut items = vec![
        ("New File", "file-plus", S::Create, A::NewFile, true),
        ("New folder", "folder-plus", S::Create, A::NewFolder, true),
    ];
    if support.canvas_graph {
        items.push((
            "New canvas",
            "layout-dashboard",
            S::Create,
            A::NewCanvas,
            true,
        ));
        items.push(("New Graph", "git-fork", S::Create, A::NewGraph, true));
    }
    items.extend([
        (
            "Open in new tab",
            "file-plus",
            S::Open,
            A::OpenInNewTab,
            is_file,
        ),
        (
            "Open to the right",
            "separator-vertical",
            S::Open,
            A::OpenToRight,
            is_file,
        ),
        (
            "Open in new window",
            "picture-in-picture-2",
            S::Open,
            A::OpenInNewWindow,
            is_file,
        ),
        (
            "Duplicate",
            "copy",
            S::Organize,
            A::Duplicate,
            can_duplicate,
        ),
        ("Move to...", "folder-tree", S::Organize, A::Move, can_move),
        (
            "Search in folder",
            "search",
            S::Organize,
            A::SearchInFolder,
            has_path,
        ),
        (
            "Copy Path",
            "clipboard",
            S::Path,
            A::CopyAbsolutePath,
            has_path,
        ),
        (
            "Copy Relative Path",
            "clipboard",
            S::Path,
            A::CopyRelativePath,
            has_path,
        ),
        (
            "Open in default app",
            "external-link",
            S::System,
            A::OpenInDefaultApp,
            is_file,
        ),
    ]);
    if let Some(reveal_label) = reveal_label {
        items.push((
            reveal_label,
            "folder-open",
            S::System,
            A::RevealInSystemExplorer,
            has_path,
        ));
    }
    items.push(("Rename...", "pen-line", S::Danger, A::Rename, can_rename));
    items.push(("Delete", "trash-2", S::Danger, A::Delete, has_path));
    items
        .into_iter()
        .map(|(label, icon, section, action, enabled)| FileTreeMenuItem {
            label,
            icon,
            section,
            action,
            enabled,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_folder_can_be_renamed_and_moved_but_not_duplicated() {
        let rows = file_tree_menu_items_with_support(false, true, None, FileActionSupport::DRIVE);
        let enabled = |action| {
            rows.iter()
                .find(|row| row.action == action)
                .is_some_and(|row| row.enabled)
        };
        assert!(enabled(FileTreeMenuAction::Rename));
        assert!(enabled(FileTreeMenuAction::Move));
        assert!(!enabled(FileTreeMenuAction::Duplicate));
    }

    #[test]
    fn a_host_without_a_file_manager_leaves_the_reveal_row_out() {
        let web = file_tree_menu_items(true, false, None);
        assert!(web
            .iter()
            .all(|row| row.action != FileTreeMenuAction::RevealInSystemExplorer));

        let desktop = file_tree_menu_items(true, false, Some("Reveal in Finder"));
        let reveal = desktop
            .iter()
            .find(|row| row.action == FileTreeMenuAction::RevealInSystemExplorer)
            .expect("desktop keeps the reveal row");
        assert_eq!(reveal.label, "Reveal in Finder");
        assert_eq!(reveal.section, FileTreeMenuSection::System);
    }

    #[test]
    fn new_graph_is_offered_on_every_files_row() {
        for (is_file, is_folder) in [(true, false), (false, true), (false, false)] {
            let rows = file_tree_menu_items(is_file, is_folder, None);
            assert!(
                rows.iter()
                    .any(|row| row.action == FileTreeMenuAction::NewGraph),
                "file={is_file} folder={is_folder}"
            );
        }
    }

    #[test]
    fn the_web_menu_leaves_out_views_the_host_cannot_open() {
        let rows = file_tree_menu_items_with_support(false, false, None, FileActionSupport::WEB);
        assert!(rows.iter().all(|row| !matches!(
            row.action,
            FileTreeMenuAction::NewCanvas | FileTreeMenuAction::NewGraph
        )));
        // Every remaining row has an icon the Web host can draw.
        assert!(rows.iter().all(|row| !row.icon.is_empty()));
    }

    #[test]
    fn web_differs_from_desktop_only_on_folder_copy_and_special_views() {
        let desktop = FileActionSupport::ALL;
        let web = FileActionSupport::WEB;
        assert_eq!(desktop.folder_rename, web.folder_rename);
        assert_eq!(desktop.folder_move, web.folder_move);
        assert!(desktop.folder_duplicate && !web.folder_duplicate);
        assert!(desktop.canvas_graph && !web.canvas_graph);
    }

    #[test]
    fn the_model_keeps_two_separators_above_danger() {
        assert_eq!(
            separators_above(
                Some(FileTreeMenuSection::System),
                FileTreeMenuSection::Danger,
            ),
            2
        );
        assert_eq!(
            separators_above(Some(FileTreeMenuSection::Path), FileTreeMenuSection::System,),
            1
        );
    }
}
