//! A thread's task moving between the workspace and a worker, as its session sees it (`makeThreadMoves`, packages/runtime/
//! src/sessions/turns/threadMoves.ts): held while it moves, and started afresh where it is now by what is said next.

use super::service::Sessions;
use crate::turns::thread_moves::{HeldForMove, MovedLead};

impl Sessions {
    /// A thread's task moved: what is said to it next goes to a fresh session where it is now, on the lead picked for there.
    pub fn moved(&self, thread_id: &str, lead: Option<MovedLead>) {
        if let Some(running) = self.0.on(thread_id) {
            let agent_id = running.agent.id.clone();
            running.now().moves.moved(&agent_id, lead);
        }
    }

    /// Holds a thread while its task moves, unless a turn is under way: none starts in the folder the move closes.
    pub fn hold_for_move(&self, thread_id: &str) -> HeldForMove {
        let Some(running) = self.0.on(thread_id) else {
            return HeldForMove::NoSession;
        };
        let mut now = running.now();
        let under_way = now.turn.is_some() || now.lead_held;
        now.moves.hold(under_way)
    }

    /// The move is over, made or not: what waited meanwhile goes where the task is.
    pub fn move_done(&self, thread_id: &str) {
        if let Some(running) = self.0.on(thread_id) {
            let was_held = running.now().moves.done();
            if was_held {
                running.wake.offer(());
            }
        }
    }
}
