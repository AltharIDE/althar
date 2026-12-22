//! A conversation and its composer as one scope of motion (the renderer's `MessageMotion`): a message sent travels from
//! the composer's queue into the thread, and back where it is taken again.

use althar_kit::motion::message_motion::MessageMotion;
use gpui_kit::{IntoElement, SharedString};

use super::composer::Queued;
use crate::shared::thread::blocks::Block;

/// What each message of a thread moves by, in the thread's order.
pub fn messages_of<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> Vec<SharedString> {
    (blocks.into_iter())
        .filter_map(|block| match block {
            Block::You(you) => Some(you.r#move.clone().into()),
            _ => None,
        })
        .collect()
}

/// `face`, holding the messages of `thread`, which move by `said`, and its composer's queue. Another thread in its place
/// is drawn afresh: nothing of one travels into the next.
pub fn moving(
    thread: &str,
    queued: &[Queued],
    said: Vec<SharedString>,
    face: impl IntoElement,
) -> MessageMotion {
    let queued = (queued.iter())
        .map(|queued| queued.r#move.clone().into())
        .collect();
    MessageMotion::new(
        SharedString::from(format!("messages {thread}")),
        queued,
        said,
        face,
    )
}
