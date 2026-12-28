//! Where a new message from the person lands: taken as the next turn, or waiting behind work already claimed
//! (packages/runtime/src/sessions/input/admission.ts). The window's optimistic send decides by the same, so a message sent
//! while a turn runs is drawn where it will stay.
//!
//! What the person says takes a place at once when a session holds the thread, so a wait for an agent slot queues only a
//! thread with no session to take it: one still to start, or one between sessions. A session merely starting is not work:
//! there is nothing ahead of what the person sends then, and it is the turn that start reads, so it shows in the thread as
//! it always has rather than in the queue. Only work already claimed or under way keeps a send waiting.

/// Where a message lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accepting {
    Now,
    Queued,
}

impl Accepting {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Now => "now",
            Self::Queued => "queued",
        }
    }
}

/// Work on a thread that keeps the next message waiting its turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnderWay {
    pub turn_running: bool,
    pub handing_over: bool,
    pub next_lead: bool,
    pub moved: bool,
    pub claimed: bool,
    pub compact_queued: bool,
    /// No session holds the thread, and it waits for a place or for its agent's usage.
    pub waiting_for_place: bool,
}

/// Where the next message lands, by what is under way.
pub fn accepting_of(work: UnderWay) -> Accepting {
    if work == UnderWay::default() {
        Accepting::Now
    } else {
        Accepting::Queued
    }
}
