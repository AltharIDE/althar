//! A canvas its agent publishes or opens beside the conversation, as it arrives (the renderer's
//! `features/canvases/arrivals.ts`, ADR-104): the newest such item the thread hears of opens on the workbench, a publish
//! following the canvas's latest version, an open at the version it named. What the thread held when the window first read
//! it opens nothing, nor what is read of it later from before: only what arrives while the person is here.

use althar_contract::{CanvasItemContentAction, ThreadItem};

use super::model::OpenCanvas;
use crate::shared::items::model::sequence_of;

/// What a thread has been heard to hold, while it is on show.
#[derive(Debug, Default)]
pub struct Arrivals {
    /// The last item's place in the thread; none until it is first read.
    last: Option<f64>,
}

impl Arrivals {
    /// The canvas to open for what `items`, the thread's as they are now, hold that they didn't.
    pub fn heard(&mut self, items: &[ThreadItem]) -> Option<OpenCanvas> {
        let last = items.iter().map(sequence_of).fold(f64::MIN, f64::max);
        let before = self
            .last
            .replace(self.last.map_or(last, |was| was.max(last)))?;
        items.iter().rev().find_map(|item| match item {
            ThreadItem::CanvasItem(item) if item.sequence.get() > before && item.content.open => {
                let opened = item.content.action == CanvasItemContentAction::Opened;
                Some(OpenCanvas {
                    canvas_id: item.content.canvas_id.clone(),
                    version: opened.then(|| item.content.version.get() as u32),
                    follow: item.content.action == CanvasItemContentAction::Published,
                })
            }
            _ => None,
        })
    }

    /// The thread is off show: what arrives meanwhile opens nothing.
    pub fn left(&mut self) {
        self.last = None;
    }
}
