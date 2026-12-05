//! The read-only Media tab: an image drawn directly, an audio player, or the
//! card a video TFT cannot decode gets.

use std::path::{Path, PathBuf};

use super::MediaCapability;
use gpui::{
    div, img, prelude::*, px, AnyElement, App, Context, FocusHandle, Focusable, IntoElement,
    ObjectFit, Render, Window,
};
use tft_media_view as media;
use tft_media_view::{MediaEmbed, MediaTheme};
use tft_plugin_api::tft_formats::FileKind;
use tft_plugin_api::{PaneHost, PaneInstance, PaneKind};
use tft_shared_ui::foundation::theme::Theme;

pub(crate) struct MediaView {
    focus: FocusHandle,
    path: Option<String>,
    absolute: Option<PathBuf>,
    kind: Option<FileKind>,
}

impl MediaView {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            path: None,
            absolute: None,
            kind: None,
        }
    }

    /// Points the tab at `path`; the vault resolves it on the next refresh.
    fn show(&mut self, path: String, cx: &mut Context<Self>) {
        if self.path.as_deref() == Some(path.as_str()) {
            return;
        }
        self.path = Some(path);
        self.absolute = None;
        self.kind = None;
        cx.notify();
    }

    fn resolve(&mut self, vault: &dyn MediaCapability, cx: &mut Context<Self>) {
        if self.absolute.is_some() {
            return;
        }
        let Some(path) = self.path.clone() else {
            return;
        };
        self.absolute = Some(vault.absolute_path(&path));
        self.kind = Some(FileKind::from_path(&path));
        cx.notify();
    }
}

impl Focusable for MediaView {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MediaView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let content = match (self.path.clone(), self.absolute.clone(), self.kind) {
            (Some(path), Some(absolute), Some(kind)) => media_body(&path, &absolute, kind, &theme),
            _ => div().into_any_element(),
        };
        div().size_full().track_focus(&self.focus).child(content)
    }
}

fn media_theme(theme: &Theme) -> MediaTheme {
    let t = &theme.tokens;
    MediaTheme {
        background_secondary: t.background_secondary,
        background_modifier_border: t.background_modifier_border,
        background_modifier_hover: t.background_modifier_hover,
        interactive_normal: t.dropdown_background,
        interactive_hover: t.interactive_hover,
        text_normal: t.text_normal,
        text_muted: t.text_muted,
    }
}

fn media_body(path: &str, absolute: &Path, kind: FileKind, theme: &Theme) -> AnyElement {
    let palette = media_theme(theme);
    match kind {
        FileKind::Image => div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(16.))
            .child(
                img(absolute.to_path_buf())
                    .max_w_full()
                    .max_h_full()
                    .object_fit(ObjectFit::Contain),
            )
            .into_any_element(),
        // A tab's player is the embed alone, 12 px in, as Obsidian draws it.
        FileKind::Audio => div()
            .size_full()
            .p(px(12.))
            .child(media::audio(
                &MediaEmbed {
                    id: 0,
                    path: path.to_string(),
                    absolute: absolute.to_path_buf(),
                },
                &palette,
            ))
            .into_any_element(),
        FileKind::Video => div()
            .size_full()
            .p(px(12.))
            .child(media::video(
                &MediaEmbed {
                    id: 0,
                    path: path.to_string(),
                    absolute: absolute.to_path_buf(),
                },
                &palette,
            ))
            .into_any_element(),
        _ => div().into_any_element(),
    }
}

pub(crate) struct MediaPaneInstance {
    view: gpui::Entity<MediaView>,
}

impl MediaPaneInstance {
    pub(crate) fn new(view: gpui::Entity<MediaView>, cx: &mut App) -> Self {
        let _ = cx;
        Self { view }
    }
}

impl PaneInstance for MediaPaneInstance {
    fn kind(&self) -> PaneKind {
        PaneKind::MEDIA
    }

    fn view(&self) -> gpui::AnyView {
        self.view.clone().into()
    }

    fn focus(&self, cx: &App) -> FocusHandle {
        self.view.read(cx).focus_handle(cx)
    }

    fn refresh(&mut self, host: &PaneHost<'_>, cx: &mut App) {
        if let Some(vault) = host.capability::<dyn MediaCapability>() {
            self.view
                .update(cx, |view, cx| view.resolve(vault.0.as_ref(), cx));
        }
    }

    fn open_path(&mut self, path: &str, host: &PaneHost<'_>, cx: &mut App) {
        self.view
            .update(cx, |view, cx| view.show(path.to_string(), cx));
        if let Some(vault) = host.capability::<dyn MediaCapability>() {
            self.view
                .update(cx, |view, cx| view.resolve(vault.0.as_ref(), cx));
        }
    }

    fn theme_changed(&mut self, cx: &mut App) {
        self.view.update(cx, |_, cx| cx.notify());
    }

    fn invalidate_document(&mut self, path: &str, cx: &mut App) {
        let absolute = {
            let view = self.view.read(cx);
            if view.path.as_deref() != Some(path) {
                return;
            }
            view.absolute.clone()
        };
        if let Some(absolute) = absolute {
            media::players(cx).invalidate(&absolute);
        }
        self.view.update(cx, |_, cx| cx.notify());
    }
}
