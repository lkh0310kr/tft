//! Prompt shapes shared by Desktop and Web. Hosts decide when a prompt is
//! needed and what the answer does; the title, detail and input wording are
//! kept together here.

use crate::prompt::{PromptAction, PromptButton, PromptSpec};

pub fn rename(path: &str, initial: &str, is_folder: bool) -> PromptSpec {
    PromptSpec {
        title: if is_folder {
            "Rename folder".into()
        } else {
            "Rename file".into()
        },
        detail: vec![path.into()],
        input: Some(initial.to_owned()),
        placeholder: "Name".into(),
        confirm: "Rename".into(),
        ..PromptSpec::default()
    }
}

pub fn move_to(path: &str, suggestions: Vec<String>, is_folder: bool) -> PromptSpec {
    PromptSpec {
        title: if is_folder {
            "Move folder to...".into()
        } else {
            "Move file to...".into()
        },
        detail: vec![path.into()],
        input: Some(String::new()),
        placeholder: "Type a folder".into(),
        suggestions,
        confirm: "Move".into(),
        ..PromptSpec::default()
    }
}

pub fn new_note(initial: &str) -> PromptSpec {
    PromptSpec {
        title: "New Markdown note".into(),
        input: Some(initial.to_owned()),
        placeholder: "Name".into(),
        confirm: "Create".into(),
        ..PromptSpec::default()
    }
}

pub fn new_folder(parent: &str, initial: &str) -> PromptSpec {
    PromptSpec {
        title: "New folder".into(),
        detail: vec![if parent.is_empty() {
            "In the vault folder".into()
        } else {
            format!("In {parent}").into()
        }],
        input: Some(initial.to_owned()),
        placeholder: "Folder name".into(),
        confirm: "Create".into(),
        ..PromptSpec::default()
    }
}

pub fn rename_heading(initial: &str) -> PromptSpec {
    PromptSpec {
        title: "Rename heading".into(),
        input: Some(initial.to_owned()),
        buttons: vec![
            PromptButton::new("Save", PromptAction::Submit).cta(),
            PromptButton::new("Cancel", PromptAction::Cancel),
        ],
        ..PromptSpec::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rename_names_the_kind_and_keeps_the_path_in_the_detail() {
        let file = rename("Notes/A.md", "A", false);
        assert_eq!(file.title, "Rename file");
        assert_eq!(file.detail[0], "Notes/A.md");
        assert_eq!(file.input.as_deref(), Some("A"));
        assert_eq!(rename("Folder", "Folder", true).title, "Rename folder");
    }

    #[test]
    fn a_new_folder_says_where_it_lands() {
        assert_eq!(new_folder("", "Untitled").detail[0], "In the vault folder");
        assert_eq!(new_folder("Notes", "Untitled").detail[0], "In Notes");
        assert_eq!(new_note("Untitled").confirm, "Create");
    }
}
