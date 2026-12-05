//! Vault-relative path helpers shared by every backend.

/// The folder part of a vault path (`""` at the root).
pub fn folder_of(path: &str) -> &str {
    match path.rfind('/') {
        Some(i) => &path[..i],
        None => "",
    }
}

pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_string()
    } else {
        format!("{folder}/{name}")
    }
}

/// The path a rename of `from` to the typed `value` lands on, or why the
/// filesystem would refuse it.
///
/// A file keeps the extension `from` has; `value` is the stem the rename
/// field holds. A folder has no extension to put back. A leading-dot name
/// has no stem, so it is renamed whole.
pub fn rename_target(from: &str, value: &str, is_folder: bool) -> Result<String, &'static str> {
    let name = from.rsplit('/').next().unwrap_or(from);
    let ext = if is_folder {
        None
    } else {
        name.rsplit_once('.')
            .and_then(|(stem, ext)| (!stem.is_empty()).then_some(ext))
    };
    crate::validate_renamed_file(value, ext)?;
    let renamed = match ext {
        Some(ext) => format!("{value}.{ext}"),
        None => value.to_string(),
    };
    Ok(join(folder_of(from), &renamed))
}

/// The folder a new attachment goes into for `attachmentFolderPath`.
pub fn attachment_folder(setting: Option<&str>, note: &str) -> String {
    let setting = setting.unwrap_or("");
    match setting.strip_prefix("./") {
        Some(under) => {
            let under = under.trim_matches('/');
            let folder = folder_of(note);
            if under.is_empty() {
                folder.to_string()
            } else {
                join(folder, under)
            }
        }
        None => setting.trim_matches('/').to_string(),
    }
}

/// The path the attachment `name` lands at.
pub fn attachment_path(setting: Option<&str>, note: &str, name: &str) -> String {
    join(&attachment_folder(setting, note), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rename_keeps_the_file_extension_and_the_folder() {
        assert_eq!(
            rename_target("Folder/Props.md", "New name", false),
            Ok("Folder/New name.md".into())
        );
        assert_eq!(
            rename_target("Folder/Board.canvas", "Board 2", false),
            Ok("Folder/Board 2.canvas".into())
        );
        assert_eq!(
            rename_target("archive.tar.gz", "new", false),
            Ok("new.gz".into())
        );
        assert_eq!(rename_target("README", "New", false), Ok("New".into()));
    }

    #[test]
    fn a_folder_rename_puts_no_extension_back() {
        assert_eq!(
            rename_target("Folder", "Renamed", true),
            Ok("Renamed".into())
        );
        assert_eq!(
            rename_target("A/v1.0", "v2.0", true),
            Ok("A/v2.0".into()),
            "a dot in a folder name is not an extension"
        );
    }

    #[test]
    fn a_leading_dot_name_is_renamed_whole() {
        assert_eq!(rename_target(".md", "New", false), Ok("New".into()));
    }

    #[test]
    fn a_refused_rename_returns_the_validator_error() {
        assert!(rename_target("Props.md", "", false).is_err());
        assert!(rename_target("Props.md", "a/b", false).is_err());
        assert!(rename_target("Props.md", &"x".repeat(300), false).is_err());
    }

    #[test]
    fn attachment_folder_settings_are_relative_absolute_or_root() {
        assert_eq!(attachment_folder(None, "Sub/Nested.md"), "");
        assert_eq!(
            attachment_folder(Some("./"), "Sub/Deep/Note.md"),
            "Sub/Deep"
        );
        assert_eq!(
            attachment_folder(Some("./Attachments/"), "Sub/Nested.md"),
            "Sub/Attachments"
        );
        assert_eq!(
            attachment_folder(Some("/Attachments/"), "Note.md"),
            "Attachments"
        );
        assert_eq!(
            attachment_path(Some("Attachments"), "Target.md", "photo.png"),
            "Attachments/photo.png"
        );
    }
}
