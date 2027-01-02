//! What a session keeps of its agent's context, and when one at rest is asked to compact it (packages/runtime/src/sessions/
//! state.ts).

use std::time::Duration;

use althar_agents::connection::{CompactionStatus, SessionEvent};
use althar_agents::servers::AgentCommand;
use althar_kit::time::TimeTold;

use super::thread::ThreadContext;
use crate::briefs::compact::{ContextUsed, context_full};

/// What a session keeps of its agent's context and of what the agent was told in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContextKept {
    /// How full it is, as the agent last said; none until it says.
    pub used: Option<ContextUsed>,
    /// The commands the agent last said it has, its skills among them, for the composer's `/`; none until it says.
    pub commands: Option<Vec<AgentCommand>>,
    /// Avoids repeating an automatic request while the agent still reports the same full context.
    pub compact_attempted: bool,
    /// The agent is compacting on its own between turns.
    pub native_compacting: bool,
    /// A lead's or the coordinator's: when it was last told the person's local date and time, and in which zone; none before
    /// its brief, or since a compaction, which may have left it out.
    pub time_told: Option<TimeTold>,
    /// A lead's or the coordinator's: the person's own instructions as it was last given them, `Some(None)` where there were
    /// none; none before its brief, or since a compaction.
    pub instructions_told: Option<Option<String>>,
    /// The latest compaction whose Althar records are still owed on a normal turn, by its number.
    owed: Option<u64>,
    compactions: u64,
}

impl ContextKept {
    /// Keeps what the agent said of its context, including a compaction it began itself, and of the commands it has.
    pub fn heard(&mut self, thread: &ThreadContext, event: &SessionEvent) {
        match event {
            SessionEvent::CommandsSeen { commands, .. } => self.commands = Some(commands.clone()),
            SessionEvent::ContextUsage { used, size, .. } => {
                self.used = Some(ContextUsed {
                    used: *used,
                    size: *size,
                });
                if !self.full(thread) {
                    self.compact_attempted = false;
                }
            }
            SessionEvent::Compaction { status, .. } => {
                self.native_compacting = *status == CompactionStatus::InProgress;
                if *status == CompactionStatus::Completed {
                    self.compact_attempted = self.full(thread);
                    self.mark_compacted(thread);
                }
            }
            _ => {}
        }
    }

    /// Its context was compacted: what it was told may have been left out, and is told again.
    pub fn mark_compacted(&mut self, thread: &ThreadContext) {
        if thread.is_told_again() {
            self.compactions += 1;
            self.owed = Some(self.compactions);
        }
        self.time_told = None;
        self.instructions_told = None;
    }

    /// The compaction whose Althar records are still to be told, for [`ContextKept::told_records`] once they were.
    pub fn owes_records(&self) -> Option<u64> {
        self.owed
    }

    /// The records were told after that compaction; one since still owes them.
    pub fn told_records(&mut self, after: u64) {
        if self.owed == Some(after) {
            self.owed = None;
        }
    }

    /// Whether its context is so full that it is to be compacted.
    pub fn full(&self, thread: &ThreadContext) -> bool {
        context_full(self.used, matches!(thread, ThreadContext::Task(_)))
    }
}

/// What a session has to do, or is waiting on, that its agent isn't asked to compact beside.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Occupied {
    pub stopping: bool,
    /// Its brief isn't told yet.
    pub briefed_next: bool,
    /// Another lead takes it from its next turn, or its agent is being set to a model or effort.
    pub changing_lead: bool,
    /// Its folder moved under it: its next turn goes to a fresh session.
    pub moved: bool,
    /// Another session is taking its place.
    pub handing_over: bool,
    /// Its delivery is held: for another try, a usage limit's reset, or the person.
    pub held: bool,
    /// Tool calls it began outside a turn haven't finished.
    pub calls_open: bool,
}

/// When a session was last in use, in milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastUse {
    /// When it became active, including one whose first words were withdrawn.
    pub opened_at: i64,
    /// When its last turn ended; none before its first.
    pub turn_ended_at: Option<i64>,
    /// When it last spoke outside a turn, or something it left running ended; none if not since its last turn began.
    pub worked_at: Option<i64>,
    /// When input was last accepted, one withdrawn before a turn could take it included.
    pub touched_at: i64,
}

impl LastUse {
    /// Since when it has been idle.
    pub fn idle_since(&self) -> i64 {
        (self.turn_ended_at.unwrap_or(self.opened_at))
            .max(self.worked_at.unwrap_or(0))
            .max(self.touched_at)
    }
}

/// Whether a session between turns is to be asked to compact: its context is full, its agent can (`compacts`), and nothing
/// else is under way.
pub fn can_compact_while_idle(
    thread: &ThreadContext,
    kept: &ContextKept,
    compacts: bool,
    occupied: Occupied,
) -> bool {
    occupied == Occupied::default()
        && !kept.compact_attempted
        && !kept.native_compacting
        && thread.is_told_again()
        && kept.full(thread)
        && compacts
}

/// Whether one that can be asked has been idle for long enough.
pub fn idle_long_enough(last: LastUse, now: i64, idle_for: Duration) -> bool {
    let idle_for = i64::try_from(idle_for.as_millis()).unwrap_or(i64::MAX);
    now - last.idle_since() >= idle_for
}
