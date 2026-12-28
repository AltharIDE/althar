//! What is happening now, for whatever listens in this runtime (packages/runtime/src/store/instance/live.ts): it is not the
//! record, which is in the store, and one that missed something reads the store. So far a call for the person: what else is
//! said is added with the module that says it.

use althar_kit::background::{Listeners, Listening};

use crate::follow_ups::CallClosed;

/// Something that just happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveEvent {
    /// A call waits on the person.
    AttentionNeeded(CallOpened),
    /// It closed: answered, or withdrawn.
    AttentionClosed(CallClosed),
}

/// A call for the person, opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallOpened {
    /// Its thread.
    pub thread_id: String,
    /// The call: an `attention_request`.
    pub attention_id: String,
    /// What it is about, in a line.
    pub title: String,
    /// Why it needs them.
    pub reason: String,
}

/// What is happening now, said to each that listens. Cloning it shares it.
#[derive(Clone, Default)]
pub struct Live(Listeners<LiveEvent>);

impl Live {
    /// None listening yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Says it to each listening now.
    pub fn tell(&self, event: LiveEvent) {
        self.0.tell(event);
    }

    /// All that is said from now on, in a queue of the listener's own.
    pub fn listen(&self) -> Listening<LiveEvent> {
        self.0.listen()
    }
}
