//! A canvas an agent publishes or opens beside its conversation, as it arrives (`arrivals.ts`, ADR-104): the newest such
//! item the thread hears of opens on the workbench, a publish following the canvas's latest version, an open at the version
//! it named. What the thread held when it was first shown opens nothing, nor does an earlier page read since: only what
//! arrives while the person is here.

use std::collections::HashSet;

use althar_contract::{CanvasItemContentAction, ThreadItem};

use super::model::OpenCanvas;
use crate::shared::items::model::id_of;

/// The canvas items a thread was known to hold.
#[derive(Default)]
pub struct Arrivals {
    known: Option<Known>,
}

struct Known {
    canvases: HashSet<String>,
    /// The thread's first item: what comes before it is an earlier page.
    first: Option<String>,
}

impl Arrivals {
    /// Shown afresh: what it holds as it is next heard is what it held.
    pub fn restart(&mut self) {
        self.known = None;
    }

    /// The thread's items now: the canvas to open, where one that asks to has arrived.
    pub fn heard(&mut self, items: &[ThreadItem]) -> Option<OpenCanvas> {
        let first = items.first().map(|item| id_of(item).to_owned());
        let canvases = items
            .iter()
            .enumerate()
            .filter_map(|(at, item)| match item {
                ThreadItem::CanvasItem(canvas) => Some((at, canvas)),
                _ => None,
            });
        let Some(known) = &mut self.known else {
            self.known = Some(Known {
                canvases: canvases.map(|(_, canvas)| canvas.id.clone()).collect(),
                first,
            });
            return None;
        };
        let since = (known.first.as_ref())
            .and_then(|first| items.iter().position(|item| id_of(item) == first))
            .unwrap_or(0);
        let mut opens = None;
        for (at, canvas) in canvases {
            let fresh = known.canvases.insert(canvas.id.clone());
            if fresh && at >= since && canvas.content.open {
                let content = &canvas.content;
                let opened = content.action == CanvasItemContentAction::Opened;
                opens = Some(OpenCanvas {
                    canvas_id: content.canvas_id.clone(),
                    version: opened.then(|| content.version.get() as u32),
                    follow: content.action == CanvasItemContentAction::Published,
                });
            }
        }
        known.first = first;
        opens
    }
}
