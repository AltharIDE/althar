//! What agents are still writing on a thread, by the item each will be (the renderer's `shared/items/useStreamed.ts`).
//! It streams to the window as `Streaming`, only while the window listens, and the store catches up behind it. So it
//! holds only while it is heard: a screen that stops listening (hidden, or gone), or a watch that broke, may miss the rest
//! of a message, and its end. What was held of it then would stand for the item from then on. So it goes as listening
//! stops or starts again, and the store's text shows until the next words stream. What the store holds in full goes too,
//! however its items arrive.
//!
//! On the coordinator's thread the view decides what is heard. Words of an item the view leaves out, before the mark of a
//! cleared view, or after it while the earlier conversation shows, are not kept; and as the view is cleared, brought
//! back, opened or closed, or the conversation wiped (its version moves), what was held goes: the words of an item still
//! being written come again whole.

use std::collections::BTreeMap;

use althar_contract::{ConversationView, ThreadItem};

use super::heard::Hearing;
use super::model::{caught_up, placed_in_view};
use crate::shared::thread::model::{Streamed, StreamedKind};

/// What of a `Streaming` event says what the words are of.
#[derive(Clone, Debug, PartialEq)]
pub struct About {
    pub kind: StreamedKind,
    pub agent_id: String,
    pub sequence: f64,
}

/// Words heard of an item on a thread, whole as they stand now; when they were first heard stays. `now` is the time as
/// the wire says it.
pub fn hear(words: &Hearing<Streamed>, item_id: &str, text: &str, about: &About, now: &str) {
    words.change(|held| {
        let mut next = held.clone();
        let at = held
            .get(item_id)
            .map_or_else(|| now.to_owned(), |was| was.at.clone());
        next.insert(
            item_id.to_owned(),
            Streamed {
                kind: about.kind,
                agent_id: about.agent_id.clone(),
                text: text.to_owned(),
                sequence: about.sequence,
                at,
            },
        );
        Some(next)
    });
}

/// What agents are still writing on a thread, held apart from the screen.
#[derive(Default)]
pub struct StreamedWords {
    thread_id: Option<String>,
    version: Option<i64>,
    words: Hearing<Streamed>,
}

impl StreamedWords {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn hearing(&self) -> &Hearing<Streamed> {
        &self.words
    }

    /// Another thread's words aren't this one's, nor are the words of a thread before its view changed: each has its
    /// own. And what the store now holds in full goes from here, as its items arrive.
    pub fn show(
        &mut self,
        thread_id: Option<&str>,
        items: &[ThreadItem],
        view: Option<&ConversationView>,
        conversation_version: Option<i64>,
    ) {
        let version = conversation_version.or(view.map(|view| view.version));
        if self.thread_id.as_deref() != thread_id || self.version != version {
            self.thread_id = thread_id.map(str::to_owned);
            self.version = version;
            self.words = Hearing::default();
        }
        self.words.change(|now| match caught_up(now, items) {
            std::borrow::Cow::Borrowed(_) => None,
            std::borrow::Cow::Owned(kept) => Some(kept),
        });
    }

    /// Heard only while listening: as the screen stops (hidden or gone), and as the watch listens again after it broke.
    pub fn forget(&self) {
        self.words.change(|now| {
            if now.is_empty() {
                None
            } else {
                Some(BTreeMap::new())
            }
        });
    }

    /// A `Streaming` event of the watch. A kind of item a newer workspace streams that this window doesn't draw shows as
    /// its item, once that lands: `kind` is none for it.
    pub fn streaming(
        &self,
        thread_id: &str,
        item_id: &str,
        text: &str,
        about: Option<About>,
        view: Option<&ConversationView>,
        now: &str,
    ) {
        if self.thread_id.as_deref() != Some(thread_id) {
            return;
        }
        let Some(about) = about else { return };
        if view.is_some_and(|view| !placed_in_view(view, about.sequence)) {
            return;
        }
        hear(&self.words, item_id, text, &about, now);
    }
}

/// What is still being written on a thread, as it streams, but what its items hold in full already.
pub fn streaming(
    heard: &BTreeMap<String, Streamed>,
    items: &[ThreadItem],
) -> BTreeMap<String, Streamed> {
    caught_up(heard, items).into_owned()
}
