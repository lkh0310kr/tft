use super::*;

impl WebWorkspace {
    pub(super) fn load_image_preview(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if self.media_previews.contains_key(&node) || !self.media_preview_loading.insert(node) {
            return;
        }
        let Some(BackendObjectId::Drive(id)) = self.vault.backend(node) else {
            self.media_preview_loading.remove(&node);
            self.media_preview_errors
                .insert(node, "The file is not stored in Google Drive.".into());
            return;
        };
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = tft_drive_web::blob_url(&id).await;
            this.update(cx, |this, cx| {
                this.media_preview_loading.remove(&node);
                match result {
                    Ok(url) => {
                        this.media_previews.insert(node, url);
                        this.media_preview_errors.remove(&node);
                    }
                    Err(error) => {
                        this.media_preview_errors.insert(node, error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn start_audio_tick(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if !self.audio_ticking.insert(node) {
            return;
        }
        let player_id = format!("tft-web-audio-{}", node.0);
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let keep_ticking = this
                .update(cx, |this, cx| {
                    let state = serde_json::from_str::<serde_json::Value>(
                        &tft_drive_web::audio_state(&player_id),
                    )
                    .unwrap_or_default();
                    let playing = state
                        .get("playing")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(false);
                    cx.notify();
                    if !playing {
                        this.audio_ticking.remove(&node);
                    }
                    playing
                })
                .unwrap_or(false);
            if !keep_ticking {
                break;
            }
        })
        .detach();
    }

    pub(super) fn load_pdf(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let path = self.vault.path(node).unwrap_or_default().to_owned();
        let cache_key = PathBuf::from(format!("/tft-drive/{}.pdf", node.0));
        if self.pdf_loaded.contains(&node) {
            for (group_id, views) in &self.group_views {
                if self
                    .model
                    .group(*group_id)
                    .and_then(|group| group.active())
                    .is_some_and(|tab| tab.node == Some(node))
                {
                    views.pdf.update(cx, |pdf, cx| {
                        pdf.load(&path, cache_key.clone(), cx);
                    });
                }
            }
            return;
        }
        if !self.pdf_loading.insert(node) {
            return;
        }
        let Some(BackendObjectId::Drive(id)) = self.vault.backend(node) else {
            self.pdf_loading.remove(&node);
            self.pdf_errors
                .insert(node, "The file is not stored in Google Drive.".into());
            return;
        };
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            let result = tft_drive_web::file_bytes(&id).await;
            this.update(cx, |this, cx| {
                this.pdf_loading.remove(&node);
                match result {
                    Ok(bytes) => {
                        this.pdf_loaded.insert(node);
                        this.pdf_errors.remove(&node);
                        let path = this.vault.path(node).unwrap_or_default().to_owned();
                        let cache_key = PathBuf::from(format!("/tft-drive/{}.pdf", node.0));
                        let views = this
                            .model
                            .groups
                            .iter()
                            .filter(|group| {
                                group.active().is_some_and(|tab| tab.node == Some(node))
                            })
                            .filter_map(|group| {
                                this.group_views
                                    .get(&group.id)
                                    .map(|views| views.pdf.clone())
                            })
                            .collect::<Vec<_>>();
                        for pdf in views {
                            let bytes = bytes.clone();
                            let path = path.clone();
                            let cache_key = cache_key.clone();
                            pdf.update(cx, |pdf, cx| {
                                pdf.load_bytes(&path, cache_key, bytes, cx);
                            });
                        }
                    }
                    Err(error) => {
                        this.pdf_errors.insert(node, error);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

}
