//! The sessions this runtime holds on its threads, as a thread's screen reads them (`Sessions.running` and `handingOver`,
//! packages/runtime/src/sessions/sessions.ts): what the record alone doesn't say.

use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::state::thread::ThreadContext;
use serde_json::{Value, json};

use super::commands::Started;
use crate::standing::line::left_running;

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

/// What the runtime's sessions hold (`summaryOf`, packages/runtime/src/sessions/state.ts).
pub struct HeldHere(pub Sessions);

impl HeldHere {
    /// What the agent of this id said it has, where its session holds the thread.
    pub fn started(&self, thread_id: &str, agent_id: &str) -> Option<Started> {
        let running = self
            .0
            .on(thread_id)
            .filter(|one| one.agent.id == agent_id)?;
        let commands = running.now().context.commands.clone();
        // A review's loads none of the repository's skills.
        let repository = match &running.thread {
            ThreadContext::Reviewer(_) => false,
            ThreadContext::Task(thread) => thread.review.is_none(),
            ThreadContext::Coordinator(_) => true,
        };
        Some(Started {
            commands,
            cwd: repository.then(|| running.thread.cwd().to_owned()),
            role: running.thread.tool_role(),
        })
    }
}

impl HeldSessions for HeldHere {
    fn on(&self, thread_id: &str) -> Option<Held> {
        let held = self.0.summary(thread_id)?;
        let background = held.background.iter().map(left_running);
        Some(Held {
            session_id: held.session_id,
            turn_running: held.turn_started_at.is_some(),
            turn_started_at: held.turn_started_at,
            turn_ended_at: held.turn_ended_at,
            context: (held.context).map(|full| json!({ "used": full.used, "size": full.size })),
            background: background.map(|one| json!(one)).collect(),
            stopping: held.stopping,
            next_lead: held.next_lead,
            handing_over: held.handing_over,
            moved: held.moved,
            held_for_recovery: held.held_for_recovery,
        })
    }

    fn handing_over(&self, thread_id: &str) -> Option<LeadChoice> {
        self.0.handing_over(thread_id)
    }
}
