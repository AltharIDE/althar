//! What an agent is writing, put where it stands as each word comes in: the turn or the round it is at work in is kept as it
//! was gathered, so a word is put in it and it alone is made again, and the rest of its thread stays the very one it was.

use std::collections::HashMap;

use super::blocks::Streaming;
use super::parts::{Part, length};
use crate::shared::items::handed::OutputSoFar;

/// The part of a thread its agent is at work in, as it was last made.
pub trait AtWork {
    /// What it is made into.
    type Made;

    /// Puts in how far a message or a thought of it has come, which said `was`: whether that is all it changes of the thread.
    fn hear(&mut self, id: &str, was: &str, text: &str) -> bool;

    /// It as of `now`.
    fn made(&self, now: &str) -> Self::Made;
}

/// Puts `text` in the message or the thought `id` among `parts`. Not where it said nothing until now or says nothing any
/// more, as what could be seen of its thread is another then; nor where what was heard of it didn't show, as the store was
/// ahead.
pub(super) fn hear_in<'a>(
    parts: impl DoubleEndedIterator<Item = &'a mut Part>,
    id: &str,
    was: &str,
    text: &str,
) -> bool {
    if was.trim().is_empty() || text.trim().is_empty() || length(text) < length(was) {
        return false;
    }
    let held = parts.rev().find_map(|part| match part {
        Part::Message(message) if message.id == id => Some(&mut message.text),
        Part::Thought(thought) if thought.id == id => Some(&mut thought.text),
        _ => None,
    });
    match held {
        Some(held) if held == was => {
            text.clone_into(held);
            true
        }
        _ => false,
    }
}

/// What of a thread streams, as it was last made.
pub struct Streams<W> {
    pub words: Streaming,
    pub printed: HashMap<String, OutputSoFar>,
    pub at_work: Option<W>,
}

/// What was heard since a thread was made.
pub enum Heard<M> {
    /// Nothing it shows.
    Nothing,
    /// What its agent is at work in says more.
    More(M),
    /// More than that: the thread is made again.
    Else,
}

impl<W: AtWork> Streams<W> {
    /// What streamed since, all else the thread is made of as it was: `words` and `printed` are as they are heard now.
    pub fn hears(
        &mut self,
        words: Streaming,
        printed: &HashMap<String, OutputSoFar>,
        now: &str,
    ) -> Heard<W::Made> {
        // What a command printed is in its tool call, which its item makes.
        if *printed != self.printed || words.len() != self.words.len() {
            return Heard::Else;
        }
        let same = words.iter().zip(&self.words).all(|(now, was)| {
            now.0 == was.0
                && (now.1.kind, &now.1.agent_id, &now.1.at)
                    == (was.1.kind, &was.1.agent_id, &was.1.at)
        });
        if !same {
            return Heard::Else;
        }
        let mut further = (words.iter().zip(self.words.values()))
            .filter(|((_, now), was)| now.text != was.text)
            .peekable();
        if further.peek().is_none() {
            return Heard::Nothing;
        }
        let Some(at_work) = &mut self.at_work else {
            return Heard::Else;
        };
        if !further.all(|((id, now), was)| at_work.hear(id, &was.text, &now.text)) {
            return Heard::Else;
        }
        self.words = words;
        Heard::More(at_work.made(now))
    }
}
