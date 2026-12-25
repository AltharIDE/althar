//! A conversation and its composer as one scope of motion (the renderer's `MessageMotion`): a message sent travels from
//! the composer's queue into the thread, and back where it is taken again.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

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

/// What the messages' places stand on beside which there are: the thread's items, the presses shown on them and what is
/// pending, as the renderer's `version` has them. Not a word streamed, nor a second ticking.
pub fn stands_on<I>(items: &Rc<I>, heard: u64, pending: bool) -> u64 {
    let mut hashed = DefaultHasher::new();
    (Rc::as_ptr(items).addr(), heard, pending).hash(&mut hashed);
    hashed.finish()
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
