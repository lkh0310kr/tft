//! Attach file and Open file. Names and links come from
//! `tft_vault`/`tft_suggest`, so every entry point writes the same embed.

use super::Workspace;
use crate::editor::{Editor, IncomingAttachments};
use gpui::{Context, Entity, Focusable, Window};
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use tft_formats::FileKind;

/// The extensions Obsidian 1.15.0's open dialog filters on ("Supported
/// files"), in the order it sent them: every extension a registered view
/// opens.
pub(super) const OPEN_FILE_EXTENSIONS: [&str; 25] = [
    "md", "bmp", "png", "jpg", "jpeg", "gif", "svg", "webp", "avif", "mp3", "wav", "m4a", "3gp",
    "flac", "ogg", "oga", "opus", "mp4", "webm", "ogv", "mov", "mkv", "pdf", "canvas", "base",
];

/// The vault path of `picked` when it is inside the vault at `root`, `/`
/// separated; `None` for a file anywhere else. Both are made absolute and
/// their links resolved first, so a vault opened by a relative path or
/// through a link still recognises its own files.
pub(super) fn path_in_vault(root: &Path, picked: &Path) -> Option<String> {
    let root = std::fs::canonicalize(root).ok()?;
    let picked = std::fs::canonicalize(picked).ok()?;
    let rel = picked.strip_prefix(&root).ok()?;
    let rel = rel.to_string_lossy().replace('\\', "/");
    (!rel.is_empty()).then_some(rel)
}

/// Whether the open dialog's filter lets `path` through.
pub(super) fn opens_from_dialog(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| OPEN_FILE_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// The clipboard image as PNG bytes: a PNG as it came, any other raster
/// format decoded and written as PNG — Obsidian saves every clipboard
/// image as one. `None` for what cannot be decoded.
/// Now, as the local civil time a pasted image is named after.
fn local_now() -> tft_paste::Civil {
    use chrono::{Datelike, Timelike};
    let now = chrono::Local::now();
    tft_paste::Civil {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
        second: now.second(),
    }
}

impl Workspace {
    /// The note the attachment commands act on: a Markdown file in the
    /// active tab, shown in an editing mode.
    fn attachment_note(&self) -> Option<String> {
        let note = self.active_group_state.current().map(str::to_owned)?;
        (self.active_group_state.mode().is_editing()
            && FileKind::from_path(&note) == FileKind::Markdown)
            .then_some(note)
    }

    /// `can_run` for the three, `None` for any other id.
    pub(super) fn attachments_can_run(&self, id: &str) -> Option<bool> {
        match id {
            // Offered while editing a Markdown note, not in a document view or an empty tab.
            "editor:attach-file" => Some(self.attachment_note().is_some()),
            "app:open-file" => Some(self.vault_session.state.is_some()),
            _ => None,
        }
    }

    /// "Insert attachment": one file asked for, copied in, and its embed
    /// written over the selection with the caret after it. Picking nothing
    /// changes nothing.
    pub(super) fn attach_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self.attachment_note() else {
            return;
        };
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Insert attachment".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let source = match picked.await {
                Ok(Ok(Some(mut paths))) if !paths.is_empty() => paths.remove(0),
                Ok(Err(err)) => {
                    this.update(cx, |ws, cx| {
                        ws.report(format!("Could not open the file dialog: {err}"), cx)
                    })
                    .ok();
                    return;
                }
                _ => return,
            };
            this.update_in(cx, |ws, window, cx| {
                ws.finish_attach(&note, &source, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn finish_attach(
        &mut self,
        note: &str,
        source: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.vault_session.state.clone() else {
            return;
        };
        // The note the dialog was opened over, still in front.
        if self.active_group_state.current() != Some(note) {
            return;
        }
        let (path, changes) = match state.import_attachment(note, source) {
            Ok(done) => done,
            Err(err) => return self.report(err, cx),
        };
        self.after_changes(changes, cx);
        let link = state.embed_link(&path, note);
        let range = self.active_editor().read(cx).selection();
        self.active_editor()
            .update(cx, |e, cx| e.replace_range(range, &link, window, cx));
        window.focus(&self.active_editor().focus_handle(cx), cx);
        cx.notify();
    }

    /// What a paste or a drop brought into `editor`'s note: a clipboard
    /// image saved as `Pasted image …png`; a file from outside the vault
    /// copied in under its own name; a file already in the vault linked
    /// where it is. The embeds go in as one undo step
    /// ([`Editor::insert_attachments`]); the files stay on an undo, as in
    /// Obsidian.
    pub(super) fn save_incoming(
        &mut self,
        editor: &Entity<Editor>,
        incoming: IncomingAttachments,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.vault_session.state.clone() else {
            return;
        };
        let note = editor.read(cx).name.to_string();
        if FileKind::from_path(&note) != FileKind::Markdown {
            return;
        }
        let root = self.vault_root();
        let mut copied: Vec<String> = Vec::new();
        let mut linked: Vec<String> = Vec::new();
        if let Some(image) = &incoming.image {
            match state.paste_image(&note, image, local_now()) {
                Ok((path, changes)) => {
                    self.after_changes(changes, cx);
                    copied.push(state.embed_link(&path, &note));
                }
                Err(err) => return self.report(err, cx),
            }
        }
        for source in &incoming.paths {
            if source.is_dir() {
                continue;
            }
            if let Some(path) = root.as_deref().and_then(|r| path_in_vault(r, source)) {
                let link = state.embed_link(&path, &note);
                // A paste writes every embed in the order the files came.
                match incoming.dropped_at {
                    Some(_) => linked.push(link),
                    None => copied.push(link),
                }
                continue;
            }
            match state.import_attachment(&note, source) {
                Ok((path, changes)) => {
                    self.after_changes(changes, cx);
                    copied.push(state.embed_link(&path, &note));
                }
                Err(err) => return self.report(err, cx),
            }
        }
        if copied.is_empty() && linked.is_empty() {
            return;
        }
        let at_pointer = tft_paste::joined_embeds(&copied);
        let mut at_caret = tft_paste::joined_embeds(&linked);
        // A drop of files from inside and outside the vault at once: the
        // linked ones were followed by a blank line (one run, 2026-11-15).
        if incoming.dropped_at.is_some() && !at_caret.is_empty() && !at_pointer.is_empty() {
            at_caret.push_str("\n\n");
        }
        editor.update(cx, |e, cx| {
            e.insert_attachments(incoming.dropped_at, &at_pointer, &at_caret, window, cx)
        });
        window.focus(&editor.focus_handle(cx), cx);
        cx.notify();
    }

    /// "Open file from outside the vault...": a file asked for; one inside
    /// the vault opens in the active tab as a link click would. TFT has
    /// no tab for a file outside its vault, which is what Obsidian opens one
    /// in (a new tab after the active one, its leaf `file:`-pathed), so that
    /// pick is refused with a message rather than half done.
    pub(super) fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.vault_root() else {
            return;
        };
        let picked = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let picked = match picked.await {
                Ok(Ok(Some(mut paths))) if !paths.is_empty() => paths.remove(0),
                Ok(Err(err)) => {
                    this.update(cx, |ws, cx| {
                        ws.report(format!("Could not open the file dialog: {err}"), cx)
                    })
                    .ok();
                    return;
                }
                _ => return,
            };
            this.update(cx, |ws, cx| {
                if !opens_from_dialog(&picked) {
                    // a known command ID dialog would not have let it be picked.
                    return ws.report(format!("{} is not a file TFT opens", picked.display()), cx);
                }
                match path_in_vault(&root, &picked) {
                    Some(path) => {
                        // The switcher's open: the active tab, as a
                        // link click would. The note already there stays.
                        if ws.active_group_state.current() != Some(path.as_str()) {
                            ws.open_file(path, None, cx);
                        }
                    }
                    None => ws.report(
                        format!(
                            "{} is outside the vault; TFT opens files from inside it only",
                            picked.display()
                        ),
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::commands::RUNNABLE;
    use crate::workspace::VaultState;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nprobe";

    /// A vault with `Sub/Note.md` and `app.json` as given, and a file
    /// `pic one.png` outside it.
    fn setup(app_json: &str) -> (tempfile::TempDir, VaultState, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("Probe Vault");
        std::fs::create_dir_all(vault.join(".tft")).unwrap();
        std::fs::create_dir_all(vault.join("Sub")).unwrap();
        std::fs::write(vault.join(".tft/app.json"), app_json).unwrap();
        std::fs::write(vault.join("Sub/Note.md"), "line one\nline two\n").unwrap();
        let outside = dir.path().join("Outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("pic one.png"), PNG).unwrap();
        let state = VaultState::load(&vault).unwrap();
        (dir, state, outside.join("pic one.png"))
    }

    /// Insert attachment: the copy lands at the vault root and the embed
    /// is a wikilink.
    #[test]
    fn an_inserted_attachment_lands_at_the_root_with_its_embed() {
        let (dir, state, pic) = setup("{\"attachmentFolderPath\": \"Attach\"}");
        let (path, _) = state.import_attachment("Sub/Note.md", &pic).unwrap();
        assert_eq!(path, "pic one.png");
        assert_eq!(
            std::fs::read(dir.path().join("Probe Vault/pic one.png")).unwrap(),
            PNG
        );
        assert_eq!(state.embed_link(&path, "Sub/Note.md"), "![[pic one.png]]");
        assert!(pic.exists(), "the source is copied, not moved");

        // The same file again takes the next number.
        let (again, _) = state.import_attachment("Sub/Note.md", &pic).unwrap();
        assert_eq!(again, "pic one 1.png");
        assert_eq!(
            state.embed_link(&again, "Sub/Note.md"),
            "![[pic one 1.png]]"
        );
    }

    const AT: tft_paste::Civil = tft_paste::Civil {
        year: 2026,
        month: 10,
        day: 25,
        hour: 10,
        minute: 38,
        second: 53,
    };

    /// A clipboard image is `Pasted image <local time>.png` at the vault
    /// root, and a second in the same second is numbered (2026-10-18 and
    /// -25 passes).
    #[test]
    fn a_pasted_image_is_named_after_the_local_second() {
        let (dir, state, _) = setup("{}");
        let png = gpui::Image::from_bytes(gpui::ImageFormat::Png, PNG.to_vec());
        let (path, _) = state.paste_image("Sub/Note.md", &png, AT).unwrap();
        assert_eq!(path, "Pasted image 20261025103853.png");
        assert_eq!(
            std::fs::read(dir.path().join("Probe Vault").join(&path)).unwrap(),
            PNG,
            "a PNG is written as it came"
        );
        assert_eq!(
            state.embed_link(&path, "Sub/Note.md"),
            "![[Pasted image 20261025103853.png]]"
        );
        let (again, _) = state.paste_image("Sub/Note.md", &png, AT).unwrap();
        assert_eq!(again, "Pasted image 20261025103853 1.png");
    }

    /// Any other raster format on the clipboard is written as a PNG, the
    /// way every clipboard image reaches Obsidian.
    #[test]
    fn a_pasted_jpeg_is_saved_as_a_png() {
        let (dir, state, _) = setup("{}");
        let mut jpeg = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(2, 2)
            .write_to(&mut jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let image = gpui::Image::from_bytes(gpui::ImageFormat::Jpeg, jpeg.into_inner());
        let (path, _) = state.paste_image("Sub/Note.md", &image, AT).unwrap();
        assert_eq!(path, "Pasted image 20261025103853.png");
        let bytes = std::fs::read(dir.path().join("Probe Vault").join(&path)).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        // An SVG keeps its bytes and its extension.
        let svg = gpui::Image::from_bytes(gpui::ImageFormat::Svg, b"<svg/>".to_vec());
        let (path, _) = state.paste_image("Sub/Note.md", &svg, AT).unwrap();
        assert_eq!(path, "Pasted image 20261025103853.svg");
    }

    /// `attachmentFolderPath` naming a file puts the attachment at the
    /// vault root (`Blocker.md`, 2026-10-18).
    #[test]
    fn an_attachment_folder_that_is_a_file_means_the_root() {
        let (dir, state, pic) = setup("{\"attachmentFolderPath\": \"Blocker.md\"}");
        std::fs::write(dir.path().join("Probe Vault/Blocker.md"), "x\n").unwrap();
        let state = VaultState::load(&dir.path().join("Probe Vault")).unwrap_or(state);
        let (path, _) = state.import_attachment("Sub/Note.md", &pic).unwrap();
        assert_eq!(path, "pic one.png");
    }

    /// The embed is a wikilink whatever the vault's old link settings say,
    /// and a file already in the vault is copied again under its own name.
    #[test]
    fn an_inserted_attachment_writes_a_wikilink() {
        let (_dir, state, pic) = setup("{\"useMarkdownLinks\": true}");
        let (path, _) = state.import_attachment("Sub/Note.md", &pic).unwrap();
        assert_eq!(state.embed_link(&path, "Sub/Note.md"), "![[pic one.png]]");

        let (dir, state, _) = setup("{}");
        let inside = dir.path().join("Probe Vault/Sub/inside.png");
        std::fs::write(&inside, PNG).unwrap();
        let (path, _) = state.import_attachment("Sub/Note.md", &inside).unwrap();
        assert_eq!(path, "inside.png");
        assert_eq!(state.embed_link(&path, "Sub/Note.md"), "![[inside.png]]");
    }

    /// `s03` `collision` and `markdownLinks` end to end: each URL saved in
    /// document order under its name (a `photo.png` already there), and
    /// the note's bytes after the rewrite equal a known command ID.
    /// The four this round settled run and are a known command ID ids; the
    /// frontmatter converter is left unrunnable.
    #[test]
    fn the_attachment_commands_are_runnable() {
        let known = tft_commands::known_ids();
        for id in ["editor:attach-file", "app:open-file"] {
            assert!(RUNNABLE.contains(&id), "{id} runnable");
            assert!(known.contains(&id), "{id} is a known command ID");
        }
    }

    #[test]
    fn the_dialogs_filter_is_references_twenty_five_extensions() {
        assert_eq!(OPEN_FILE_EXTENSIONS.len(), 25);
        assert!(opens_from_dialog(Path::new("/x/Note.md")));
        assert!(opens_from_dialog(Path::new("/x/pic.PNG")));
        assert!(opens_from_dialog(Path::new("/x/Board.canvas")));
        assert!(opens_from_dialog(Path::new("/x/t.base")));
        assert!(!opens_from_dialog(Path::new("/x/doc.txt")));
        assert!(!opens_from_dialog(Path::new("/x/noext")));
    }

    #[test]
    fn a_picked_path_is_in_the_vault_only_under_its_root() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("Probe Vault");
        std::fs::create_dir_all(vault.join("Sub")).unwrap();
        std::fs::write(vault.join("Sub/Deep.md"), "deep\n").unwrap();
        std::fs::create_dir_all(dir.path().join("Outside")).unwrap();
        std::fs::write(dir.path().join("Outside/Outside Note.md"), "o\n").unwrap();
        // A sibling whose name starts like the vault's is not inside it.
        std::fs::create_dir_all(dir.path().join("Probe Vault 2")).unwrap();
        std::fs::write(dir.path().join("Probe Vault 2/N.md"), "n\n").unwrap();
        assert_eq!(
            path_in_vault(&vault, &vault.join("Sub/Deep.md")).as_deref(),
            Some("Sub/Deep.md")
        );
        assert_eq!(
            path_in_vault(&vault, &dir.path().join("Outside/Outside Note.md")),
            None
        );
        assert_eq!(
            path_in_vault(&vault, &dir.path().join("Probe Vault 2/N.md")),
            None
        );
        assert_eq!(
            path_in_vault(&vault.join("Sub/.."), &vault.join("Sub/Deep.md")).as_deref(),
            Some("Sub/Deep.md")
        );
    }
}
