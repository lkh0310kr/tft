//! Geometry of a file-tree row, shared by the native and Web workspaces.

pub const ROW_HEIGHT: f32 = 26.;
/// The focus ring border, which lies inside the row's box.
pub const ROW_RING: f32 = 2.;
pub const INDENT_START: f32 = 8.;
pub const INDENT_STEP: f32 = 20.;
pub const MARKER_WIDTH: f32 = 14.;
pub const MARKER_GAP: f32 = 4.;
pub const DRAG_WASH_ALPHA: f32 = 0.1;
pub const DRAG_WASH_RADIUS: f32 = 4.;

/// The left edge of a row's content at `depth`.
pub fn indent(depth: usize) -> f32 {
    INDENT_START + depth as f32 * INDENT_STEP
}
