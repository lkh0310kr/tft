//! Attach file, Download attachments and Open file. Names and links come from
//! `tft_vault`/`tft_suggest`, so every entry point writes the same embed.

use super::{Changes, Modal, VaultState, Workspace};
use crate::editor::{Editor, IncomingAttachments};
use gpui::{App, AppContext, Context, Entity, Focusable, IntoElement, Subscription, Window};
use serde_json::Value;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use tft_formats::FileKind;
use tft_vault::attachments as att;
use tft_vault::FileChange;

pub(super) mod download_modal;

use download_modal::{DownloadEvent, DownloadModal};

/// The extensions Obsidian 1.15.0's open dialog filters on ("Supported
/// files"), in the order it sent them: every extension a registered view
/// opens.
pub(super) const OPEN_FILE_EXTENSIONS: [&str; 25] = [
    "md", "bmp", "png", "jpg", "jpeg", "gif", "svg", "webp", "avif", "mp3", "wav", "m4a", "3gp",
    "flac", "ogg", "oga", "opus", "mp4", "webm", "ogv", "mov", "mkv", "pdf", "canvas", "base",
];

/// Attachment-specific transient UI state.
#[derive(Default)]
pub(super) struct AttachmentState {
    downloads: Option<DownloadsModal>,
}

/// The download modal while it is up, and the note it was opened for.
struct DownloadsModal {
    view: Entity<DownloadModal>,
    _subscription: Subscription,
    note: String,
}

impl AttachmentState {
    fn set_downloads(&mut self, downloads: DownloadsModal) {
        self.downloads = Some(downloads);
    }

    fn take_downloads(&mut self) -> Option<DownloadsModal> {
        self.downloads.take()
    }

    fn downloads_element(&self) -> Option<gpui::AnyElement> {
        self.downloads
            .as_ref()
            .map(|downloads| downloads.view.clone().into_any_element())
    }

    fn describe_downloads(&self, cx: &App) -> Option<Value> {
        self.downloads
            .as_ref()
            .map(|downloads| downloads.view.read(cx).describe())
    }
}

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

impl VaultState {
    /// The embed of the vault file `target` written in `note`: the path in
    /// `newLinkFormat`, `useMarkdownLinks` choosing the shape, and no
    /// display text -- `![](pic%20one.png)` where autocompletion's row
    /// writes the name in the brackets (Insert attachment, 1.15.0).
    pub(super) fn embed_link(&self, target: &str, note: &str) -> String {
        let mut resolver = self.cache().resolver().clone();
        resolver.insert(target);
        let opts = tft_suggest::Options {
            format: self.link_format(),
            markdown_links: false,
        };
        att::with_alt(
            &tft_suggest::file_link(&resolver, target, note, true, &opts),
            "",
        )
    }

    /// Writes `bytes` as the attachment `stem.ext` of `note`: the folder
    /// `attachmentFolderPath` gives, created if missing, and the next free
    /// name in it.
    pub(super) fn add_attachment(
        &self,
        note: &str,
        stem: &str,
        ext: &str,
        bytes: &[u8],
    ) -> Result<(String, Changes), String> {
        let mut folder = tft_vault::ops::attachment_folder(None, note);
        let mut vault = self.vault.write().unwrap_or_else(|e| e.into_inner());
        // A setting that names a file, not a folder, puts the attachment at
        // the vault root (`Blocker.md`, 2026-10-18).
        if !folder.is_empty() && !vault.folders().contains(&folder) && vault.exists(&folder) {
            folder.clear();
        }
        let (path, files) = vault
            .add_attachment(&folder, stem, ext, bytes)
            .map_err(|e| e.user_message())?;
        drop(vault);
        Ok((path, self.absorb(files)))
    }

    /// Copies the file at `source` (anywhere on disk, the vault included)
    /// in as an attachment of `note`, under its own name.
    pub(super) fn import_attachment(
        &self,
        note: &str,
        source: &Path,
    ) -> Result<(String, Changes), String> {
        let name = source
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .ok_or_else(|| format!("{} is not a file", source.display()))?;
        let (stem, ext) = tft_paste::split_name(&name);
        let bytes = std::fs::read(source)
            .map_err(|e| format!("Could not read {}: {e}", source.display()))?;
        self.add_attachment(note, &stem, &ext, &bytes)
    }

    /// Saves an image from the clipboard as `Pasted image <local
    /// yyyyMMddHHmmss>.png` beside `note`.
    pub(super) fn paste_image(
        &self,
        note: &str,
        image: &gpui::Image,
        at: tft_paste::Civil,
    ) -> Result<(String, Changes), String> {
        let (stem, ext, bytes) = match png_bytes(image) {
            Some(png) => {
                let (stem, ext) = tft_paste::saved_name(tft_paste::Incoming::ClipboardImage, at);
                (stem, ext, png)
            }
            // What nothing here decodes (SVG, a damaged image) keeps its
            // bytes and its own extension under the same name.
            None => (
                tft_paste::attachment::pasted_image_stem(at),
                own_extension(image.format()).to_string(),
                image.bytes().to_vec(),
            ),
        };
        self.add_attachment(note, &stem, &ext, &bytes)
    }
}

/// The clipboard image as PNG bytes: a PNG as it came, any other raster
/// format decoded and written as PNG — Obsidian saves every clipboard
/// image as one. `None` for what cannot be decoded.
fn png_bytes(image: &gpui::Image) -> Option<Vec<u8>> {
    use gpui::ImageFormat as F;
    let format = match image.format() {
        F::Png => return Some(image.bytes().to_vec()),
        F::Jpeg => image::ImageFormat::Jpeg,
        F::Webp => image::ImageFormat::WebP,
        F::Gif => image::ImageFormat::Gif,
        F::Bmp => image::ImageFormat::Bmp,
        F::Tiff => image::ImageFormat::Tiff,
        F::Ico => image::ImageFormat::Ico,
        F::Pnm => image::ImageFormat::Pnm,
        _ => return None,
    };
    let decoded = image::load_from_memory_with_format(image.bytes(), format).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    decoded.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn own_extension(format: gpui::ImageFormat) -> &'static str {
    use gpui::ImageFormat as F;
    match format {
        F::Png => "png",
        F::Jpeg => "jpg",
        F::Webp => "webp",
        F::Gif => "gif",
        F::Svg => "svg",
        F::Bmp => "bmp",
        F::Tiff => "tiff",
        F::Ico => "ico",
        F::Pnm => "pnm",
    }
}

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
            // Offered while editing a Markdown note, not in a reading view or an empty tab.
            "editor:attach-file" | "editor:download-attachments" => {
                Some(self.attachment_note().is_some())
            }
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

    /// "Download attachments for current file": the notice when the note
    /// has no remote image, else the modal over its URLs.
    pub(super) fn start_download_attachments(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(note) = self.attachment_note() else {
            return;
        };
        let urls = att::distinct_urls(&att::external_embeds(self.active_editor().read(cx).text()));
        if urls.is_empty() {
            return self.report(att::NOTHING_TO_DOWNLOAD, cx);
        }
        let view = cx.new(|cx| DownloadModal::new(urls, cx));
        let subscription =
            cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
                DownloadEvent::Download(urls) => {
                    let urls = urls.clone();
                    this.close_downloads(window, cx);
                    this.download_attachments(urls, window, cx);
                }
                DownloadEvent::Close => this.close_downloads(window, cx),
            });
        self.close_editor_suggest(cx);
        window.focus(&view.focus_handle(cx), cx);
        self.attachments.set_downloads(DownloadsModal {
            view,
            _subscription: subscription,
            note,
        });
        self.overlay.modal = Modal::Downloads;
        cx.notify();
    }

    fn close_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let note = self.attachments.take_downloads().map(|d| d.note);
        if self.overlay.modal == Modal::Downloads {
            self.close_modal(window, cx);
        }
        if note.is_some() && note.as_deref() == self.active_group_state.current() {
            window.focus(&self.active_editor().focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Fetches `urls` one after another, saving each as it arrives; when
    /// every one came back the note's embeds of them are rewritten and the
    /// count reported. The first failure ends the run with no notice and no
    /// rewrite, the files already saved left where they are -- a known command ID
    /// behaviour for a 404 and for a refused connection.
    fn download_attachments(
        &mut self,
        urls: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(note) = self.active_group_state.current().map(str::to_owned) else {
            return;
        };
        if urls.is_empty() {
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let mut links: Vec<(String, String)> = Vec::new();
            for url in urls {
                let fetch_url = url.clone();
                let got = cx
                    .background_executor()
                    .spawn(async move { crate::remote::download(&fetch_url) })
                    .await;
                let Ok(got) = got else {
                    return;
                };
                let (stem, ext) = att::downloaded_name(&url, got.content_type.as_deref());
                let saved = this.update(cx, |ws, cx| {
                    let state = ws.vault_session.state.clone()?;
                    match state.add_attachment(&note, &stem, &ext, &got.bytes) {
                        Ok((path, changes)) => {
                            ws.after_changes(changes, cx);
                            Some(state.embed_link(&path, &note))
                        }
                        Err(err) => {
                            ws.report(err, cx);
                            None
                        }
                    }
                });
                match saved {
                    Ok(Some(link)) => links.push((url, link)),
                    _ => return,
                }
            }
            this.update_in(cx, |ws, window, cx| {
                ws.rewrite_downloaded(&note, &links, window, cx)
            })
            .ok();
        })
        .detach();
    }

    fn rewrite_downloaded(
        &mut self,
        note: &str,
        links: &[(String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.vault_session.state.clone() else {
            return;
        };
        if self.active_group_state.current() == Some(note) {
            let (_, edits) = att::rewrite(self.active_editor().read(cx).text(), links);
            self.active_editor()
                .update(cx, |e, cx| e.replace_ranges(edits, window, cx));
        } else {
            // The note left the tab while the files came in: its bytes on
            // disk are rewritten instead.
            let written = (|| -> Result<Changes, String> {
                let abs = state.vault().write_path(note).map_err(|e| e.to_string())?;
                let text = std::fs::read_to_string(&abs).map_err(|e| e.to_string())?;
                let (new, _) = att::rewrite(&text, links);
                tft_vault::write_no_follow(&abs, new.as_bytes()).map_err(|e| e.to_string())?;
                Ok(state.absorb(vec![FileChange::Modified(note.to_string())]))
            })();
            match written {
                Ok(changes) => self.after_changes(changes, cx),
                Err(err) => return self.report(err, cx),
            }
        }
        self.report(att::downloaded_notice(links.len()), cx);
    }

    /// The modal's element, for the overlay.
    pub(super) fn downloads_element(&self) -> Option<gpui::AnyElement> {
        self.attachments.downloads_element()
    }

    pub(super) fn describe_downloads(&self, cx: &App) -> Option<Value> {
        self.attachments.describe_downloads(cx)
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
    #[test]
    fn downloaded_attachments_rewrite_the_note_to_references_bytes() {
        let m = "http://127.0.0.1:9343";
        let note = format!(
            "a ![]({m}/img/photo.png) b\n![alt]({m}/img/two%20words.png)\n[link]({m}/img/pic.jpg)\n\
             ![x]({m}/png-noext)\n![j]({m}/jpeg-noext)\n![q]({m}/img/photo.png?size=2)\n\
             ![sized|100]({m}/img/pic.jpg)\n![t]({m}/img/again/photo.png \"a title\")\n\
             <img src=\"{m}/img/pic.jpg\">\n![[{m}/img/photo.png]]\n![pdf]({m}/doc.pdf)\n"
        );
        let types = |url: &str| -> &'static str {
            if url.contains("jpeg") || url.ends_with(".jpg") {
                "image/jpeg"
            } else if url.ends_with(".pdf") {
                "application/pdf"
            } else {
                "image/png"
            }
        };
        let expected = format!(
            "a ![[photo 1.png]] b\n![[two%20words.png|alt]]\n[link]({m}/img/pic.jpg)\n\
             ![[Image.png|x]]\n![[Image.jpg|j]]\n![[photo 2.png|q]]\n![[pic.jpg|sized]]\n\
             ![[photo 3.png|t]]\n<img src=\"{m}/img/pic.jpg\">\n![[{m}/img/photo.png]]\n\
             ![[doc.pdf|pdf]]\n"
        );
        let (dir, state, _) = setup("{\"useMarkdownLinks\": true}");
        std::fs::write(dir.path().join("Probe Vault/photo.png"), b"existing").unwrap();
        let urls = att::distinct_urls(&att::external_embeds(&note));
        assert_eq!(urls.len(), 8);
        let mut links = Vec::new();
        for url in &urls {
            let (stem, ext) = att::downloaded_name(url, Some(types(url)));
            let (path, _) = state
                .add_attachment("Sub/Page.md", &stem, &ext, PNG)
                .unwrap();
            links.push((url.clone(), state.embed_link(&path, "Sub/Page.md")));
        }
        let (out, _) = att::rewrite(&note, &links);
        assert_eq!(out, expected);
        assert_eq!(
            std::fs::read(dir.path().join("Probe Vault/photo.png")).unwrap(),
            b"existing"
        );
    }

    /// The four this round settled run and are a known command ID ids; the
    /// frontmatter converter is left unrunnable.
    #[test]
    fn the_attachment_commands_are_runnable() {
        let known = tft_commands::known_ids();
        for id in [
            "editor:attach-file",
            "editor:download-attachments",
            "app:open-file",
        ] {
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
