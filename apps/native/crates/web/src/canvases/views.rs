//! Where a canvas view loads and where a navigation in it may go: `CanvasTarget`, `loadAddress` and `canvasNavigation`
//! of `apps/desktop/src/main/canvases/views.ts`. `reachesAlthar` is `crate::rules::reaches_althar`. What Electron does
//! there that can't be had: the `WebContentsView`s, their sessions and protocol handler, permission handlers and the
//! window-open handler (`startCanvases`); the CEF helper has its own.

use url::Url;

use super::address::{BOARDS_GROUND, canvas_address, canvas_address_of, canvas_host};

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

/// What a navigation inside a canvas view does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Navigation {
    /// On, within its own version.
    Go,
    /// Out, to the person's browser.
    Outside,
    /// Nowhere.
    Refuse,
}

/// Where a navigation inside a canvas view goes.
pub fn canvas_navigation(address: &str, target: &CanvasTarget) -> Navigation {
    if let Some(asked) = canvas_address_of(address) {
        return if asked.host == canvas_host(&target.canvas_id) && asked.version == target.version {
            Navigation::Go
        } else {
            Navigation::Refuse
        };
    }
    match Url::parse(address) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Navigation::Outside,
        _ => Navigation::Refuse,
    }
}
