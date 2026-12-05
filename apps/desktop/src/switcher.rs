//! Desktop's quick-switcher candidates: every offered file and its aliases.
//! The view itself is `tft_app::quick_switcher`; Desktop owns this vault
//! snapshot, the modal around the panel and opening the chosen path.

use crate::workspace::VaultState;
use tft_cache::frontmatter_aliases;

/// The candidates the shared switcher ranks. Excluded files stay in the list
/// (ranked last) and are left out of its recent files, as in Obsidian 1.15.1
/// (observed 2026-11-16, `excluded-files.mjs` steps s03 and s10).
pub fn candidates(state: &VaultState) -> Vec<tft_app::file_switcher::QuickSwitcherCandidate> {
    let mut candidates = Vec::new();
    let show_unsupported = tft_formats::defaults::SHOW_UNSUPPORTED_FILES;
    let switcher = state.switcher();
    let vault = state.vault();
    let cache = state.cache();
    for file in vault.files() {
        if !tft_app::file_switcher::offers(file.kind, show_unsupported, &switcher) {
            continue;
        }
        let label = tft_app::file_switcher::quick_switcher_file_label(&file.path);
        let downranked = state.is_excluded(&file.path);
        candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
            path: file.path.clone(),
            label,
            alias: false,
            downranked,
        });
        if let Some(meta) = cache.file(&file.path) {
            for alias in frontmatter_aliases(meta) {
                candidates.push(tft_app::file_switcher::QuickSwitcherCandidate {
                    path: file.path.clone(),
                    label: alias,
                    alias: true,
                    downranked,
                });
            }
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use tft_formats::config::SwitcherConfig;
    use tft_formats::FileKind;

    fn config(attachments: bool, all_types: bool) -> SwitcherConfig {
        SwitcherConfig {
            show_attachments: Some(attachments),
            show_all_file_types: Some(all_types),
            ..SwitcherConfig::default()
        }
    }

    /// A vault with no `switcher.json`: notes, canvases and attachments are
    /// offered; unknown extensions are not.
    #[test]
    fn the_defaults_match_a_vault_with_no_switcher_json() {
        let d = SwitcherConfig::default();
        assert!(tft_app::file_switcher::offers(
            FileKind::Markdown,
            false,
            &d
        ));
        assert!(tft_app::file_switcher::offers(FileKind::Canvas, false, &d));
        assert!(tft_app::file_switcher::offers(FileKind::Image, false, &d));
        assert!(tft_app::file_switcher::offers(FileKind::Pdf, false, &d));
        assert!(!tft_app::file_switcher::offers(FileKind::Other, true, &d));
    }

    #[test]
    fn show_attachments_off_hides_the_attachment_kinds_only() {
        let c = config(false, false);
        for kind in [
            FileKind::Image,
            FileKind::Audio,
            FileKind::Video,
            FileKind::Pdf,
        ] {
            assert!(
                !tft_app::file_switcher::offers(kind, true, &c),
                "{kind:?} was still offered"
            );
        }
        assert!(tft_app::file_switcher::offers(FileKind::Markdown, true, &c));
        assert!(tft_app::file_switcher::offers(FileKind::Canvas, true, &c));
    }

    /// The switcher's own "Show all file types" has to be on *and* the
    /// vault has to be listing unsupported files at all.
    #[test]
    fn an_unknown_extension_needs_both_gates() {
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            false,
            &config(true, false)
        ));
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            true,
            &config(true, false)
        ));
        assert!(!tft_app::file_switcher::offers(
            FileKind::Other,
            false,
            &config(true, true)
        ));
        assert!(tft_app::file_switcher::offers(
            FileKind::Other,
            true,
            &config(true, true)
        ));
    }
}
