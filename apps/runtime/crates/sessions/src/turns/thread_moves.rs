//! A thread's task moving between the workspace and a worker, as its turns see it (packages/runtime/src/sessions/turns/
//! threadMoves.ts): held while it moves, so no turn starts in the folder the move brings back and closes, and marked moved
//! once it has, so its next turn starts afresh where it is now. A session keeps one behind its own lock, with what else says
//! whether a turn runs.

use crate::lead_choice::LeadChoice;

/// The model and effort a lead starts on where it moved, as the person picked them for where it went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovedLead {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// Whether a thread is held for a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeldForMove {
    /// No session has it: there is nothing to hold.
    NoSession,
    /// A turn is under way, or being delivered: it isn't held.
    Turn,
    Held,
}

/// Where a session stands with its task's moves, and who leads it next.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moves {
    /// Who leads it from its next turn, where the person or a tool changed that while it worked or waited: taken up between
    /// turns, as what is said to it next is delivered, never in one.
    pub next_lead: Option<LeadChoice>,
    /// Its folder moved under it: what is said to it next goes to a fresh session there, handed the work so far, since an
    /// agent's session can't follow its folder.
    pub moved: bool,
    pub moved_lead: Option<MovedLead>,
    /// Its task is moving now: no turn starts until the move is over. What is said meanwhile waits, and goes where the task
    /// is then.
    pub moving: bool,
}

impl Moves {
    /// The task moved. A model picked for where it went is the fresh session's: a pick for its next turn here, of the same
    /// agent (`agent_id`, the session's), goes with it.
    pub fn moved(&mut self, agent_id: &str, lead: Option<MovedLead>) {
        self.moved = true;
        if lead.is_some() {
            self.moved_lead = lead;
            self.next_lead = self
                .next_lead
                .take()
                .filter(|next| next.agent_id != agent_id);
        }
    }

    /// Holds it for a move, where no turn is under way. Read and held in one step, with nothing between: a turn that begins
    /// after this sees the hold at its dispatch, and one being delivered already (its lead taken up, its prompt not out yet)
    /// counts as `under_way`, so the two never run together.
    pub fn hold(&mut self, under_way: bool) -> HeldForMove {
        if under_way {
            return HeldForMove::Turn;
        }
        self.moving = true;
        HeldForMove::Held
    }

    /// The move is over: whether it was held, and what waits is to be looked at again.
    pub fn done(&mut self) -> bool {
        std::mem::take(&mut self.moving)
    }
}
