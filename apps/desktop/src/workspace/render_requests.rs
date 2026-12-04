//! UI requests received without a `Window` and consumed by the next Workspace render.

use crate::editor::{Editor, IncomingAttachments};
use gpui::Entity;

#[derive(Default)]
pub(super) struct RenderRequests {
    /// A canvas asked for a vault file: `true` for media, `false` for a note.
    canvas_pick: Option<bool>,
    title_rename: Option<String>,
    slash: Vec<(Entity<Editor>, Option<String>)>,
    attachments: Vec<(Entity<Editor>, IncomingAttachments)>,
}

impl RenderRequests {
    pub(super) fn request_canvas_pick(&mut self, media: bool) {
        self.canvas_pick = Some(media);
    }

    pub(super) fn take_canvas_pick(&mut self) -> Option<bool> {
        self.canvas_pick.take()
    }

    pub(super) fn request_title_rename(&mut self, title: String) {
        self.title_rename = Some(title);
    }

    pub(super) fn take_title_rename(&mut self) -> Option<String> {
        self.title_rename.take()
    }

    pub(super) fn request_slash(&mut self, editor: Entity<Editor>, command: Option<String>) {
        self.slash.push((editor, command));
    }

    pub(super) fn take_slash(&mut self) -> Vec<(Entity<Editor>, Option<String>)> {
        std::mem::take(&mut self.slash)
    }

    pub(super) fn request_attachments(
        &mut self,
        editor: Entity<Editor>,
        attachments: IncomingAttachments,
    ) {
        self.attachments.push((editor, attachments));
    }

    pub(super) fn take_attachments(&mut self) -> Vec<(Entity<Editor>, IncomingAttachments)> {
        std::mem::take(&mut self.attachments)
    }
}
