pub mod minimap;

use crate::vault_state::VaultState;
use tft_formats::FileKind;

/// Finds `path` in the vault, case-insensitively, giving back the path as
/// the vault spells it and the file's kind.
pub fn locate(state: &VaultState, path: &str) -> Option<(String, FileKind)> {
    let vault = state.vault();
    if let Some(file) = vault
        .files()
        .iter()
        .find(|f| f.path.eq_ignore_ascii_case(path))
    {
        return Some((file.path.clone(), file.kind));
    }
    // Not in the scan (a file that just appeared, a folder the scan skips):
    // the disk has the last word.
    if vault.exists(path) {
        let ext = path.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
        return Some((path.to_string(), FileKind::from_extension(ext)));
    }
    None
}

/// A node's `subpath` as the subpath part of a link body, so the link
/// parser reads it. Obsidian writes it with its `#`; one written without is
/// taken as a heading all the same.
pub fn subpath_linktext(subpath: &str) -> String {
    if subpath.starts_with('#') {
        subpath.to_string()
    } else {
        format!("#{subpath}")
    }
}
