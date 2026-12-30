//! The sessions this runtime holds, as a thread's screen reads them (`summaryOf`, packages/runtime/src/sessions/state.ts).

use althar_rt_read::thread::commands::Started;
use althar_rt_read::thread::held::{Held, HeldSessions};
use althar_rt_sessions::lead_choice::LeadChoice;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_sessions::state::thread::ThreadContext;
use serde_json::json;

use althar_rt_read::standing::line::left_running;

/// What `sessions` holds.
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
