//! The sessions this runtime holds on its threads, as a thread's screen reads them (`Sessions.running` and `handingOver`,
//! packages/runtime/src/sessions/sessions.ts): what the record alone doesn't say.

use althar_rt_sessions::lead_choice::LeadChoice;
use serde_json::Value;

/// A session held on a thread, as it stands now (`RunningSummary`, packages/runtime/src/sessions/state.ts).
#[derive(Clone, Debug, Default)]
pub struct Held {
    pub session_id: String,
    pub turn_running: bool,
    /// When the turn running started, and when its last ended, in milliseconds.
    pub turn_started_at: Option<i64>,
    pub turn_ended_at: Option<i64>,
    /// How full its context is, as the contract has it; none until its agent says.
    pub context: Option<Value>,
    /// What it left running in the background, as the contract has each.
    pub background: Vec<Value>,
    pub stopping: bool,
    /// Who leads from its next turn, where that was changed.
    pub next_lead: Option<LeadChoice>,
    /// Another is taking the thread over from it.
    pub handing_over: bool,
    /// Its folder moved under it, or is moving.
    pub moved: bool,
    /// Its turn is tried again only once the person says so.
    pub held_for_recovery: bool,
}

/// What says which sessions are held.
pub trait HeldSessions: Send + Sync {
    fn on(&self, thread_id: &str) -> Option<Held>;
    /// Who takes a thread over, while the session it was on is let go of for it.
    fn handing_over(&self, thread_id: &str) -> Option<LeadChoice>;
}

/// A runtime with no sessions of its own.
pub struct NothingHeld;

impl HeldSessions for NothingHeld {
    fn on(&self, _: &str) -> Option<Held> {
        None
    }

    fn handing_over(&self, _: &str) -> Option<LeadChoice> {
        None
    }
}
