//! File-tree actions and new-file naming shared by Desktop and Web.
//!
//! The hosts still own prompts, Drive filesystem calls, and opening views;
//! what a target can do, what a new file is called, and whether creation
//! replaces the active tab are decided here.

use tft_formats::FileKind;

use crate::vault::VaultSnapshot;

/// Which organize actions a host can perform on folders. Files always
/// support rename, move and duplicate; a backend that cannot copy a folder
/// (Drive) turns only that row off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileActionSupport {
    pub folder_rename: bool,
    pub folder_move: bool,
    pub folder_duplicate: bool,
    /// The host has Canvas and Graph panes, so the Files menu offers to
    /// create those files.
    pub canvas_graph: bool,
}

impl FileActionSupport {
    pub const ALL: Self = Self {
        folder_rename: true,
        folder_move: true,
        folder_duplicate: true,
        canvas_graph: true,
    };

    /// Google Drive can rename and move a folder, but has no folder copy.
    pub const DRIVE: Self = Self {
        folder_duplicate: false,
        ..Self::ALL
    };

    /// The Web host: Drive-backed, and with no Canvas or Graph pane.
    pub const WEB: Self = Self {
        canvas_graph: false,
        ..Self::DRIVE
    };
}

impl Default for FileActionSupport {
    fn default() -> Self {
        Self::ALL
    }
}

/// The vault-relative path `from` takes when renamed to `value`: the same
/// validator and extension rules in every host.
pub fn renamed_path(from: &str, value: &str, is_folder: bool) -> Result<String, String> {
    let to = tft_formats::paths::rename_target(from, value, is_folder).map_err(str::to_string)?;
    tft_formats::files::validate_relative_path(&to).map_err(str::to_string)?;
    Ok(to)
}

/// Which view a file kind activates. Hosts still own how that view is
/// created and focused; the classification is shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocumentActivation {
    Text,
    Graph,
    Canvas,
    Pdf,
    Media,
    Other,
}

pub fn document_activation(kind: FileKind) -> DocumentActivation {
    match kind {
        FileKind::Markdown => DocumentActivation::Text,
        FileKind::Graph => DocumentActivation::Graph,
        FileKind::Canvas => DocumentActivation::Canvas,
        FileKind::Pdf => DocumentActivation::Pdf,
        FileKind::Image | FileKind::Audio | FileKind::Video => DocumentActivation::Media,
        FileKind::RadialTree | FileKind::Other => DocumentActivation::Other,
    }
}

/// Whether creating `kind` keeps the open document in place and opens the
/// new file in another tab. Notes replace the active document; canvases and
/// graphs get their own tab.
pub fn new_file_opens_new_tab(kind: FileKind, has_open_document: bool) -> bool {
    has_open_document && matches!(kind, FileKind::Canvas | FileKind::Graph)
}

/// The first free `Untitled.md` in `folder`, numbered as the filesystem
/// vocabulary does (`Untitled`, `Untitled 1`, ...).
pub fn available_note_path(snapshot: &VaultSnapshot, folder: &str) -> String {
    snapshot.available_path(folder, "Untitled", "md")
}

/// The first free `Untitled` folder in `folder`.
pub fn available_folder_path(snapshot: &VaultSnapshot, folder: &str) -> String {
    snapshot.available_path(folder, "Untitled", "")
}

/// A new note starts empty. The name prompt supplies the title; writing an
/// H1 here would make every created note differ from Desktop's.
pub fn new_note_contents() -> &'static str {
    ""
}

/// The first free copy name beside `path`: `Note 1.md`, `Folder 1`, ...
pub fn duplicate_target(snapshot: &VaultSnapshot, path: &str) -> String {
    let folder = path
        .rsplit_once('/')
        .map(|(folder, _)| folder)
        .unwrap_or("");
    let name = path.rsplit('/').next().unwrap_or(path);
    let is_folder = snapshot.is_dir(path);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((stem, ext)) if !is_folder && !stem.is_empty() => (stem, ext),
        _ => (name, ""),
    };
    snapshot.available_path(folder, stem, ext)
}

/// The folders a Move prompt offers: the root (unless the item already sits
/// there), every folder but the item itself, its descendants and its current
/// parent.
pub fn move_destinations(folders: &[String], path: &str) -> Vec<String> {
    let own_prefix = format!("{path}/");
    let parent = path
        .rsplit_once('/')
        .map(|(parent, _)| parent)
        .unwrap_or("");
    let mut suggestions = vec!["/".to_owned()];
    suggestions.extend(
        folders
            .iter()
            .filter(|folder| {
                folder.as_str() != path
                    && !folder.starts_with(&own_prefix)
                    && folder.as_str() != parent
            })
            .cloned(),
    );
    if parent.is_empty() {
        suggestions.remove(0);
    }
    suggestions
}

/// The vault path a dangling link creates. A link that names a folder path
/// keeps that path; a bare name goes into `default_parent`.
pub fn linked_note_path(link_path: &str, default_parent: &str, kind: FileKind) -> Option<String> {
    let link = link_path.trim().trim_matches('/');
    if link.is_empty() {
        return None;
    }
    let ext = match kind {
        FileKind::Canvas => "canvas",
        FileKind::Graph => "graph",
        _ => "md",
    };
    let stem = link
        .strip_suffix(".md")
        .or_else(|| link.strip_suffix(".canvas"))
        .or_else(|| link.strip_suffix(".graph"))
        .unwrap_or(link);
    let path = format!("{stem}.{ext}");
    Some(if link.contains('/') {
        path
    } else {
        tft_formats::paths::join(default_parent, &path)
    })
}

/// The folder a note created from `source_path`'s link goes into, following
/// `newFileLocation` and `newFileFolderPath`.
pub fn new_note_folder(
    new_file_location: Option<&str>,
    new_file_folder_path: Option<&str>,
    source_path: &str,
    folder_exists: impl Fn(&str) -> bool,
) -> String {
    match new_file_location {
        Some("current") => tft_formats::paths::folder_of(source_path).to_owned(),
        Some("folder") => {
            let path = new_file_folder_path
                .unwrap_or_default()
                .trim_matches('/')
                .replace('\\', "/");
            if folder_exists(&path) {
                path
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tft_formats::files::VaultFile;

    fn snapshot(files: &[&str], folders: &[&str]) -> VaultSnapshot {
        VaultSnapshot::new(
            files
                .iter()
                .map(|path| VaultFile {
                    path: (*path).to_owned(),
                    kind: FileKind::from_path(path),
                    size: 0,
                    mtime: 0,
                    ctime: 0,
                })
                .collect(),
            folders.iter().map(|path| (*path).to_owned()).collect(),
        )
    }

    #[test]
    fn new_notes_and_folders_take_the_next_number() {
        let vault = snapshot(
            &["Untitled.md", "Notes/Untitled.md", "Notes/Untitled 1.md"],
            &["Untitled"],
        );
        assert_eq!(available_note_path(&vault, ""), "Untitled 1.md");
        assert_eq!(available_note_path(&vault, "Notes"), "Notes/Untitled 2.md");
        assert_eq!(available_folder_path(&vault, ""), "Untitled 1");
    }

    #[test]
    fn a_duplicate_keeps_the_extension_or_the_folder_name() {
        let vault = snapshot(&["Note.md", "Note 1.md", "Folder/Note.md"], &["Folder"]);
        assert_eq!(duplicate_target(&vault, "Note.md"), "Note 2.md");
        assert_eq!(
            duplicate_target(&vault, "Folder/Note.md"),
            "Folder/Note 1.md"
        );
        assert_eq!(duplicate_target(&vault, "Folder"), "Folder 1");
    }

    #[test]
    fn file_kinds_map_to_the_view_that_activates_them() {
        assert_eq!(
            document_activation(FileKind::Markdown),
            DocumentActivation::Text
        );
        assert_eq!(
            document_activation(FileKind::Graph),
            DocumentActivation::Graph
        );
        assert_eq!(
            document_activation(FileKind::Canvas),
            DocumentActivation::Canvas
        );
        assert_eq!(document_activation(FileKind::Pdf), DocumentActivation::Pdf);
        assert_eq!(
            document_activation(FileKind::Image),
            DocumentActivation::Media
        );
        assert_eq!(
            document_activation(FileKind::Other),
            DocumentActivation::Other
        );
    }

    #[test]
    fn only_canvas_and_graph_keep_an_open_document_in_place() {
        assert!(new_file_opens_new_tab(FileKind::Canvas, true));
        assert!(new_file_opens_new_tab(FileKind::Graph, true));
        assert!(!new_file_opens_new_tab(FileKind::Markdown, true));
        assert!(!new_file_opens_new_tab(FileKind::Canvas, false));
    }

    #[test]
    fn move_offers_every_folder_but_the_item_its_children_and_its_parent() {
        let folders = ["A", "A/B", "A/B/C", "D"]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(
            move_destinations(&folders, "A/B"),
            vec!["/".to_owned(), "D".to_owned()]
        );
        assert_eq!(
            move_destinations(&folders, "Note.md"),
            vec![
                "A".to_owned(),
                "A/B".to_owned(),
                "A/B/C".to_owned(),
                "D".to_owned()
            ],
        );
    }

    #[test]
    fn a_dangling_link_keeps_its_folder_and_gets_an_extension() {
        assert_eq!(
            linked_note_path("Projects/New idea", "", FileKind::Markdown),
            Some("Projects/New idea.md".into())
        );
        assert_eq!(
            linked_note_path("Board.canvas", "Notes", FileKind::Canvas),
            Some("Notes/Board.canvas".into())
        );
        assert_eq!(
            linked_note_path("New", "Notes", FileKind::Markdown),
            Some("Notes/New.md".into())
        );
        assert_eq!(linked_note_path("   ", "", FileKind::Markdown), None);
    }

    #[test]
    fn a_new_note_folder_follows_the_app_setting() {
        let exists = |path: &str| path == "Projects";
        assert_eq!(
            new_note_folder(Some("current"), None, "Notes/A.md", exists),
            "Notes"
        );
        assert_eq!(
            new_note_folder(Some("folder"), Some("Projects"), "Notes/A.md", exists),
            "Projects"
        );
        assert_eq!(
            new_note_folder(Some("folder"), Some("Missing"), "Notes/A.md", exists),
            ""
        );
        assert_eq!(new_note_folder(None, None, "Notes/A.md", exists), "");
    }
}
