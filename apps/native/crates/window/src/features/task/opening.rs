//! What opens a task's thread: what the person asked for, in their words, with the images and files they sent
//! (`TaskView.tsx`'s `openingOf`).

use althar_contract::ThreadSnapshot;

use crate::shared::thread::blocks::{Block, Delivery, YouBlock};
use crate::shared::thread::rounds::RoundBlock;
use crate::shared::words::ago;

/// The id of what opens the thread.
pub const REQUEST: &str = "request";

/// What the person asked for, once the thread's start is held; none for a task they asked nothing of.
pub fn opening_of(
    snapshot: &ThreadSnapshot,
    earlier: bool,
    now: jiff::Timestamp,
) -> Option<RoundBlock> {
    let task = &snapshot.task;
    let asked =
        task.request.is_some() || task.request_pictures.is_some() || task.request_files.is_some();
    if !asked || earlier {
        return None;
    }
    Some(RoundBlock::Block(Block::You(YouBlock {
        id: REQUEST.to_owned(),
        r#move: format!("message:{REQUEST}"),
        text: task.request.clone().unwrap_or_default(),
        at: task
            .started_at
            .as_deref()
            .map(|at| ago(at, now))
            .unwrap_or_default(),
        delivery: Delivery::Delivered,
        links: Vec::new(),
        pictures: task.request_pictures.clone().unwrap_or_default(),
        files: task.request_files.clone().unwrap_or_default(),
        comments: None,
    })))
}
