//! Shared page-preview sources and their vault-configured modifier behavior.

use std::time::Duration;

pub use tft_plugin_api::PagePreviewSource as Source;

/// Whether a vault path can appear in a page preview. Only Markdown notes
/// preview as notes; other file kinds use their own views.
pub fn is_previewable(path: &str) -> bool {
    tft_formats::FileKind::from_path(path) == tft_formats::FileKind::Markdown
}

/// A resolved preview target: the note path and its `#subpath` (empty when
/// the link names the whole note).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotePreview {
    pub path: String,
    pub subpath: String,
}

/// Splits a resolved path and its link body into the preview target, or
/// answers `None` for a kind that does not preview as a note.
pub fn note_preview(path: String, target: &str) -> Option<NotePreview> {
    if !is_previewable(&path) {
        return None;
    }
    Some(NotePreview {
        path,
        subpath: target
            .find('#')
            .map(|at| target[at..].to_owned())
            .unwrap_or_default(),
    })
}

/// Pending and shown preview entries plus their timer guards. Hosts keep
/// the preview content, views and editors; this owns the stack transitions.
pub struct PreviewStack<P, S> {
    pub pending: Option<P>,
    pub shown: Vec<S>,
    pub schedule: PreviewSchedule,
}

impl<P, S> Default for PreviewStack<P, S> {
    fn default() -> Self {
        Self {
            pending: None,
            shown: Vec::new(),
            schedule: PreviewSchedule::default(),
        }
    }
}

impl<P, S> PreviewStack<P, S> {
    pub fn is_empty(&self) -> bool {
        self.pending.is_none() && self.shown.is_empty()
    }

    /// Queues `pending` and invalidates every older show and hide timer.
    pub fn begin_show(&mut self, pending: P) -> u64 {
        self.pending = Some(pending);
        self.schedule.begin_show()
    }

    pub fn begin_hide(&mut self) -> u64 {
        self.schedule.begin_hide()
    }

    pub fn show_is(&self, generation: u64) -> bool {
        self.schedule.show_is(generation)
    }

    pub fn hide_is(&self, generation: u64) -> bool {
        self.schedule.hide_is(generation)
    }

    pub fn cancel(&mut self) {
        self.schedule.cancel();
        self.pending = None;
    }

    pub fn invalidate_show(&mut self) {
        self.schedule.invalidate_show();
    }

    pub fn truncate(&mut self, keep: usize) {
        if self.shown.len() <= keep {
            return;
        }
        self.shown.truncate(keep);
        if self.pending.as_ref().is_some_and(|_| keep == 0) {
            self.pending = None;
        }
    }

    pub fn clear(&mut self) {
        self.pending = None;
        self.shown.clear();
        self.schedule.cancel();
    }
}

/// Timer guards for one page-preview source. A show invalidates older show
/// and hide timers; a hide invalidates only older hide timers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewSchedule {
    show: u64,
    hide: u64,
}

impl PreviewSchedule {
    pub fn begin_show(&mut self) -> u64 {
        self.show = self.show.wrapping_add(1);
        self.hide = self.hide.wrapping_add(1);
        self.show
    }

    pub fn begin_hide(&mut self) -> u64 {
        self.hide = self.hide.wrapping_add(1);
        self.hide
    }

    pub fn invalidate_show(&mut self) {
        self.show = self.show.wrapping_add(1);
    }

    pub fn cancel(&mut self) {
        self.show = self.show.wrapping_add(1);
        self.hide = self.hide.wrapping_add(1);
    }

    pub fn show_generation(&self) -> u64 {
        self.show
    }

    pub fn hide_generation(&self) -> u64 {
        self.hide
    }

    pub fn show_is(&self, generation: u64) -> bool {
        self.show == generation
    }

    pub fn hide_is(&self, generation: u64) -> bool {
        self.hide == generation
    }
}

/// The popover box inside its border, the space between it and the
/// hovered element, and the margin kept from the window edge.
pub const POPOVER_WIDTH: f32 = 450.;
pub const POPOVER_HEIGHT: f32 = 400.;
pub const POPOVER_GAP: f32 = 10.;
pub const POPOVER_EDGE: f32 = 10.;

/// The popover's left edge for an element whose left edge is at
/// `anchor_left`: the same x, pushed left until the box's right edge is
/// [`POPOVER_EDGE`] inside the window, and never off its left side.
pub fn popover_left(anchor_left: f32, viewport_width: f32) -> f32 {
    anchor_left
        .min(viewport_width - POPOVER_EDGE - (POPOVER_WIDTH + 2.))
        .max(0.)
}

/// How many nested page-preview layers both hosts allow.
pub const DEPTH_LIMIT: usize = 8;

/// Delay before showing a page-preview popover after hovering its source.
pub const SHOW_DELAY: Duration = Duration::from_millis(300);
/// Delay before hiding page-preview popovers after leaving their source and popover.
pub const HIDE_DELAY: Duration = Duration::from_millis(300);

/// Whether a hover preview source is enabled by the vault configuration.
pub fn requires_mod(source: Source, config: &tft_formats::config::PagePreviewConfig) -> bool {
    match source {
        Source::Reading => config.preview.unwrap_or(false),
        Source::Editor => config.editor.unwrap_or(true),
        Source::Files => config.files.unwrap_or(true),
        Source::TabHeader => config.tab_header.unwrap_or(true),
        Source::Graph => config.graph.unwrap_or(true),
    }
}

/// How a host's preview stack behaves. The host owns the popover views and
/// timers; the decisions about which gesture may start one, how deep the
/// stack may go, and which layers a hide timer leaves are shared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewPolicy {
    pub show_delay: Duration,
    pub hide_delay: Duration,
    pub depth_limit: usize,
}

impl PreviewPolicy {
    pub fn new(depth_limit: usize) -> Self {
        Self {
            show_delay: SHOW_DELAY,
            hide_delay: HIDE_DELAY,
            depth_limit,
        }
    }

    /// Whether this hover may raise a preview: a Files row with Mod is an
    /// open-in-new-tab gesture, not a preview one, and a source that needs
    /// Mod wants it held.
    pub fn gesture_allows(&self, source: Source, requires_mod: bool, secondary: bool) -> bool {
        !(source == Source::Files && secondary) && (!requires_mod || secondary)
    }

    /// Whether a link at `depth` (0 for a view) may open another popover.
    pub fn depth_allows(&self, depth: usize) -> bool {
        depth < self.depth_limit
    }
}

/// One popover layer as the keep decision sees it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewLayer {
    pub over: bool,
    pub editing: bool,
    /// The pending hover sits on this layer.
    pub pending: bool,
}

/// How many layers a hide timer leaves. A layer stays while the pointer is
/// on it, it is editing, or the pending hover sits on it; a pending hover
/// below the stack still keeps the layers up to its depth.
pub fn kept_layers(layers: &[PreviewLayer], pending_depth: usize) -> usize {
    let alive = layers
        .iter()
        .rposition(|layer| layer.over || layer.editing || layer.pending)
        .map_or(0, |ix| ix + 1);
    alive.max(pending_depth)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_markdown_notes_preview_as_notes() {
        assert!(is_previewable("Folder/Note.md"));
        assert!(!is_previewable("Board.canvas"));
        assert!(!is_previewable("Paper.pdf"));
        let preview = note_preview("Folder/Note.md".into(), "Note#Heading").unwrap();
        assert_eq!(preview.path, "Folder/Note.md");
        assert_eq!(preview.subpath, "#Heading");
        assert!(note_preview("Paper.pdf".into(), "Paper").is_none());
    }

    #[test]
    fn a_show_invalidates_both_timers_and_a_hide_only_older_hides() {
        let mut schedule = PreviewSchedule::default();
        let show = schedule.begin_show();
        let hide = schedule.begin_hide();
        assert!(schedule.show_is(show));
        assert!(schedule.hide_is(hide));

        let next_show = schedule.begin_show();
        assert!(schedule.show_is(next_show));
        assert!(!schedule.show_is(show));
        assert!(!schedule.hide_is(hide));

        let next_hide = schedule.begin_hide();
        assert!(schedule.show_is(next_show));
        assert!(!schedule.hide_is(hide));
        assert!(schedule.hide_is(next_hide));
    }

    #[test]
    fn a_popover_keeps_its_anchor_x_and_stays_inside_the_window() {
        assert_eq!(popover_left(20., 1000.), 20.);
        assert_eq!(
            popover_left(900., 1000.),
            1000. - POPOVER_EDGE - (POPOVER_WIDTH + 2.)
        );
        assert_eq!(popover_left(-20., 1000.), 0.);
    }

    #[test]
    fn the_mod_gesture_does_not_preview_a_files_row_or_ignore_a_required_mod() {
        let policy = PreviewPolicy::new(8);
        assert!(!policy.gesture_allows(Source::Files, false, true));
        assert!(policy.gesture_allows(Source::Files, false, false));
        assert!(!policy.gesture_allows(Source::Editor, true, false));
        assert!(policy.gesture_allows(Source::Editor, true, true));
    }

    #[test]
    fn a_hide_leaves_over_editing_pending_and_pending_depth_layers() {
        let policy = PreviewPolicy::new(8);
        assert!(policy.depth_allows(0));
        assert!(!policy.depth_allows(8));

        let layers = [
            PreviewLayer {
                over: true,
                ..Default::default()
            },
            PreviewLayer::default(),
            PreviewLayer {
                editing: true,
                ..Default::default()
            },
            PreviewLayer::default(),
        ];
        assert_eq!(kept_layers(&layers, 0), 3);
        assert_eq!(kept_layers(&layers, 4), 4);
        assert_eq!(
            kept_layers(
                &[PreviewLayer {
                    pending: true,
                    ..Default::default()
                }],
                0
            ),
            1
        );
    }
}
