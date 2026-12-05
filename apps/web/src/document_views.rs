use super::*;

impl WebWorkspace {
    pub(super) fn render_drive_preview_notice(
        &self,
        group_id: u64,
        node: NodeId,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let kind = self
            .vault
            .node(node)
            .and_then(|node| match &node.kind {
                NodeKind::File(meta) => Some(meta.kind),
                NodeKind::Folder => None,
            })
            .unwrap_or(tft_formats::FileKind::Other);
        if kind == tft_formats::FileKind::Image {
            if let Some(url) = self.media_previews.get(&node) {
                return div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(
                        img(SharedUri::from(url.clone()))
                            .max_w_full()
                            .max_h_full()
                            .object_fit(ObjectFit::Contain),
                    )
                    .into_any_element();
            }
        }
        if kind == tft_formats::FileKind::Audio {
            if let Some(url) = self.media_previews.get(&node) {
                let player_id = format!("tft-web-audio-{}", node.0);
                let state = serde_json::from_str::<serde_json::Value>(&tft_drive_web::audio_state(
                    &player_id,
                ))
                .unwrap_or_default();
                let playing = state
                    .get("playing")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let muted = state
                    .get("muted")
                    .and_then(serde_json::Value::as_bool)
                    .unwrap_or(false);
                let position = state
                    .get("position")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let duration = state
                    .get("duration")
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0);
                let error = state
                    .get("error")
                    .and_then(serde_json::Value::as_str)
                    .filter(|error| !error.is_empty())
                    .map(str::to_owned);
                let fraction = if duration > 0.0 {
                    (position / duration).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let audio_url = url.clone();
                let play_player_id = player_id.clone();
                let control = div()
                    .id(format!("web-audio-toggle-{}", node.0))
                    .w(px(40.))
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(20.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let _ = tft_drive_web::toggle_audio(&play_player_id, &audio_url);
                        this.start_audio_tick(node, cx);
                        cx.notify();
                    }))
                    .child(tft_shared_ui::foundation::assets::icon(
                        if playing { "pause" } else { "play" },
                        18.,
                        theme.tokens.text_normal,
                    ));
                let audio_url = url.clone();
                let mute_player_id = player_id.clone();
                let mute = div()
                    .id(format!("web-audio-mute-{}", node.0))
                    .w(px(32.))
                    .h(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(16.))
                    .cursor_pointer()
                    .hover(|style| style.bg(theme.tokens.background_modifier_hover))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let _ = tft_drive_web::toggle_audio_mute(&mute_player_id, &audio_url);
                        cx.notify();
                    }))
                    .child(tft_shared_ui::foundation::assets::icon(
                        if muted { "volume-x" } else { "volume-2" },
                        16.,
                        theme.tokens.text_normal,
                    ));
                let track_bounds: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>> =
                    std::rc::Rc::new(std::cell::Cell::new(None));
                let seek_to = {
                    let player_id = player_id.clone();
                    let bounds = track_bounds.clone();
                    move |x: Pixels| {
                        if duration <= 0.0 {
                            return;
                        }
                        if let Some(bounds) = bounds.get() {
                            let width = f32::from(bounds.size.width);
                            if width > 0.0 {
                                let fraction =
                                    (f32::from(x - bounds.origin.x) / width).clamp(0.0, 1.0);
                                tft_drive_web::seek_audio(
                                    &player_id,
                                    duration * f64::from(fraction),
                                );
                            }
                        }
                    }
                };
                let seek_down = seek_to.clone();
                let seek_bar = div()
                    .id(format!("web-audio-seek-{}", node.0))
                    .flex_1()
                    .min_w(px(0.))
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |event: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        seek_down(event.position.x);
                    })
                    .on_mouse_move(move |event: &MouseMoveEvent, _, _| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            seek_to(event.position.x);
                        }
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(4.))
                            .rounded(px(2.))
                            .bg(theme.tokens.text_muted.opacity(0.45))
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .h_full()
                                    .w(relative(fraction as f32))
                                    .rounded(px(2.))
                                    .bg(theme.tokens.text_normal),
                            )
                            .child({
                                let stored_bounds = track_bounds.clone();
                                canvas(
                                    move |bounds, _, _| stored_bounds.set(Some(bounds)),
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .size_full()
                            }),
                    );
                return div()
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(24.))
                    .child(
                        div()
                            .w(px(420.))
                            .max_w_full()
                            .p(px(16.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_secondary)
                            .child(control)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .text_size(px(theme.base_font_size))
                                            .text_color(theme.tokens.text_normal)
                                            .child("Audio"),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(theme.base_font_size * 0.85))
                                            .text_color(theme.tokens.text_muted)
                                            .child(clock(position)),
                                    )
                                    .child(seek_bar)
                                    .children(error.map(|error| {
                                        div()
                                            .text_size(px(theme.base_font_size * 0.85))
                                            .text_color(theme.tokens.background_modifier_error)
                                            .child(error)
                                    })),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(78.))
                                    .text_right()
                                    .text_size(px(theme.base_font_size * 0.85))
                                    .text_color(theme.tokens.text_muted)
                                    .child(clock(duration)),
                            )
                            .child(mute),
                    )
                    .into_any_element();
            }
        }
        if kind == tft_formats::FileKind::Video {
            if let Some(url) = self.media_previews.get(&node) {
                let video_url = url.clone();
                let title = self
                    .vault
                    .path(node)
                    .and_then(|path| path.rsplit('/').next())
                    .unwrap_or("Video")
                    .to_owned();
                let player_title = title.clone();
                return div()
                    .size_full()
                    .flex()
                    .items_start()
                    .justify_center()
                    .pt(px(24.))
                    .child(
                        div()
                            .w(px(480.))
                            .max_w_full()
                            .p(px(20.))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(12.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(theme.tokens.background_modifier_border)
                            .bg(theme.tokens.background_secondary)
                            .child(tft_shared_ui::foundation::assets::icon(
                                "film",
                                32.,
                                theme.tokens.text_muted,
                            ))
                            .child(
                                div()
                                    .text_size(px(theme.base_font_size))
                                    .text_color(theme.tokens.text_normal)
                                    .child(title),
                            )
                            .child(
                                tft_shared_ui::specific::workspace::workspace_empty_action(
                                    format!("web-video-play-{group_id}"),
                                    "Play video",
                                    None,
                                    theme,
                                )
                                .on_click(cx.listener(
                                    move |_, _, _, _| {
                                        tft_drive_web::open_video_player(&video_url, &player_title);
                                    },
                                )),
                            ),
                    )
                    .into_any_element();
            }
        }
        let label = match kind {
            tft_formats::FileKind::Pdf => "PDF",
            tft_formats::FileKind::Image => "Image",
            tft_formats::FileKind::Audio => "Audio",
            tft_formats::FileKind::Video => "Video",
            _ => "File",
        };
        tft_shared_ui::specific::workspace::workspace_notice(
            format!("{label} preview is available in Google Drive"),
            self.media_preview_errors
                .get(&node)
                .or_else(|| self.pdf_errors.get(&node))
                .map(|error| format!("{label} preview could not load: {error}"))
                .unwrap_or_else(|| {
                    if matches!(
                        kind,
                        tft_formats::FileKind::Image
                            | tft_formats::FileKind::Audio
                            | tft_formats::FileKind::Video
                    ) && self.media_preview_loading.contains(&node)
                    {
                        format!("Loading {} preview…", label.to_lowercase())
                    } else if kind == tft_formats::FileKind::Pdf && self.pdf_loading.contains(&node)
                    {
                        "Loading PDF…".to_owned()
                    } else {
                        "This file stays in your workspace tab. Open its Drive preview to view it."
                            .to_owned()
                    }
                }),
            tft_shared_ui::specific::workspace::workspace_empty_action(
                format!("web-drive-preview-{group_id}"),
                "Open in Google Drive",
                None,
                theme,
            )
            .on_click(cx.listener(move |this, _, _, _| {
                if let Some(BackendObjectId::Drive(id)) = this.vault.backend(node) {
                    tft_drive_web::open_drive_file(id);
                }
            })),
            theme,
        )
        .into_any_element()
    }
}

/// `1:05` / `1:02:03`, for the Drive audio preview.
fn clock(seconds: f64) -> String {
    let s = if seconds.is_finite() && seconds > 0.0 {
        seconds.floor() as u64
    } else {
        0
    };
    let (h, m, s) = (s / 3600, (s / 60) % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}
