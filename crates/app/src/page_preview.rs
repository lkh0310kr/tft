//! Shared page-preview sources and their vault-configured modifier behavior.

use std::time::Duration;

pub use tft_plugin_api::PagePreviewSource as Source;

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
