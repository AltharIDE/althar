//! Where a canvas's page loads (`apps/desktop/src/main/canvases/views.ts`). Where a navigation in it may go is
//! [`crate::rules::steer_canvas`].

use super::address::{BOARDS_GROUND, canvas_address};

/// What a window asks to show beside a conversation: a version of a canvas, by its manifest's digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CanvasTarget {
    pub project_id: String,
    pub canvas_id: String,
    pub version: u32,
    pub manifest: String,
    /// A canvas of boards, drawn on Althar's ground rather than from its entry.
    pub boards: bool,
}

/// Where a version is loaded: its entry, or Althar's ground for a canvas of boards.
pub fn load_address(target: &CanvasTarget) -> String {
    canvas_address(
        &target.canvas_id,
        target.version,
        if target.boards { BOARDS_GROUND } else { "" },
    )
}
