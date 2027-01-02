//! A conversation and its composer as one scope of motion (the renderer's `MessageMotion`): a message sent travels from
//! the composer's queue into the thread, and back where it is taken again.

use std::rc::Rc;

use althar_contract::{TaskCard, ThreadItem};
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

/// What the messages' places stand on beside which there are: what the thread holds above the last of them, as that
/// alone moves one in it. What comes under the last, a reply's first words in Thinking's place, moves none: the view
/// going down after it to the thread's end isn't a message moving, as Electron has it (`VirtualBlocks`' `settle`).
pub struct StandsOn<B> {
    above: Vec<Rc<B>>,
    moved: u64,
}

impl<B> Default for StandsOn<B> {
    fn default() -> StandsOn<B> {
        StandsOn {
            above: Vec::new(),
            moved: 0,
        }
    }
}

impl<B: PartialEq> StandsOn<B> {
    /// Another number than the last as what stands above the last of the messages (`said` tells one) is no longer what
    /// it was.
    pub fn of(&mut self, blocks: &[Rc<B>], said: impl Fn(&B) -> bool) -> u64 {
        let last = blocks.iter().rposition(|block| said(block)).unwrap_or(0);
        let above = &blocks[..last];
        let same = above.len() == self.above.len()
            && above
                .iter()
                .zip(&self.above)
                .all(|(now, was)| Rc::ptr_eq(now, was) || now == was);
        if !same {
            self.above = above.to_vec();
            self.moved += 1;
        }
        self.moved
    }
}

/// The tasks' cards a thread holds, as they last were: one that folds under the last message brings it down, and it
/// slides ([`MessageMotion::under`]). Nothing else under a message moves it.
#[derive(Default)]
pub struct Folding {
    cards: Vec<TaskCard>,
    moved: u64,
}

impl Folding {
    /// Another number than the last as a card is no longer what it was.
    pub fn of(&mut self, items: &[ThreadItem]) -> u64 {
        let cards = items.iter().filter_map(|item| match item {
            ThreadItem::TaskItem(item) => Some(&item.content),
            _ => None,
        });
        if !cards.clone().eq(&self.cards) {
            self.cards = cards.cloned().collect();
            self.moved += 1;
        }
        self.moved
    }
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

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::StandsOn;

    #[test]
    fn what_comes_under_the_last_message_moves_none() {
        let said = |block: &&str| block.starts_with("you");
        let blocks = |all: &[&'static str]| all.iter().map(|one| Rc::new(*one)).collect::<Vec<_>>();
        let mut stands = StandsOn::default();
        let thinking = stands.of(&blocks(&["card", "you: why", "thinking"]), said);
        // The reply's words take Thinking's place, and more comes under them.
        let words = stands.of(&blocks(&["card", "you: why", "words", "actions"]), said);
        assert_eq!(words, thinking);
        // The card above folds to a line.
        let folded = stands.of(&blocks(&["line", "you: why", "words", "actions"]), said);
        assert_ne!(folded, words);
    }
}
