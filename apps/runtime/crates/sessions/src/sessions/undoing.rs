//! A turn undone from a message of the person's (`undoTurn`, packages/runtime/src/sessions/sessions.ts): its thread takes no
//! turn meanwhile, its session is stopped, and its goal paused, before a file goes back. What is said to it then waits.

use std::sync::Arc;

use althar_kit::background::Latch;
use althar_kit::errors::{ErrorCode, UndoRefusedWhy};
use althar_record::Envelope;
use althar_rt_store::live::TurnStopper;
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, ReadError};

use super::running::{StopReason, StopRequest};
use super::{Core, Sessions, locked};
use crate::goals::rounds::pause_goal;
use crate::turns::checkpoints::UndoError;
use crate::turns::undo::Undone;

/// What a goal paused by an undo says.
const UNDONE: &str = "The conversation was undone. Check the work before resuming.";

/// A thread held for an undo of its, until it is dropped: whatever waited to be said to it is said then.
struct Undoing<'a> {
    core: &'a Core,
    thread_id: &'a str,
    over: Arc<Latch>,
}

impl<'a> Undoing<'a> {
    fn of(core: &'a Core, thread_id: &'a str) -> Self {
        let over = Arc::new(Latch::default());
        locked(&core.undoing).insert(thread_id.to_owned(), over.clone());
        Self {
            core,
            thread_id,
            over,
        }
    }
}

impl Drop for Undoing<'_> {
    fn drop(&mut self) {
        locked(&self.core.undoing).remove(self.thread_id);
        self.over.open();
    }
}

impl Sessions {
    /// Undoes the turn a message was delivered in, and the conversation after it: the worktrees go back to what they held, what
    /// the person said is given back, and the agent that heard it is stopped. Once by its command, and to its end, whoever
    /// asked for it lets it go.
    pub async fn undo_turn(&self, envelope: Envelope, item_id: &str) -> Result<Undone, UndoError> {
        let (core, item_id) = (self.0.clone(), item_id.to_owned());
        let undoing = async move { core.undo_turn(envelope, &item_id).await };
        let undoing = self
            .0
            .background
            .fork("Sessions.undoTurn", &self.0.closing, undoing);
        undoing.join().await.done().unwrap_or_else(|| {
            let ended = "Althar was closing before it was done";
            Err(ReadError::unreadable("an undo", ended).into())
        })
    }
}

impl Core {
    async fn undo_turn(
        self: &Arc<Self>,
        envelope: Envelope,
        item_id: &str,
    ) -> Result<Undone, UndoError> {
        let id = item_id.to_owned();
        let of = self.reads.run(Lane::Interactive, move |connection| {
            let of = "SELECT thread_id FROM thread_items WHERE id = ?1";
            first(connection, of, [id], |row| row.get::<_, String>(0))
        });
        let Some(thread_id) = of.await? else {
            return Err(ActError::not_found("message", item_id).into());
        };
        let undo = self.undoes(envelope, item_id, &thread_id);
        self.locks.with_lock(&thread_id, undo).await
    }

    async fn undoes(
        self: &Arc<Self>,
        envelope: Envelope,
        item_id: &str,
        thread_id: &str,
    ) -> Result<Undone, UndoError> {
        if let Some(before) = self.undo.answered(&envelope).await? {
            return Ok(before);
        }
        let target = self.undo.target(item_id).await?;
        self.undo.can_undo(&target).await?;
        // Held before it is looked at, so no turn is taken between the look and the stop.
        let _undoing = Undoing::of(self, thread_id);
        if let Some(running) = self.on(thread_id) {
            let busy = {
                let now = running.now();
                now.turn.is_some() || !now.background.is_empty() || !now.calls_open.is_empty()
            };
            if busy {
                let (why, files) = (UndoRefusedWhy::StopFirst, Vec::new());
                return Err(ErrorCode::UndoRefused { why, files }.into());
            }
            self.stop_running(
                &running,
                StopRequest::Completed(StopReason::Stopped(Some(TurnStopper::Person))),
            )
            .await;
        }
        let paused = thread_id.to_owned();
        let paused = self.ledger.write(None, move |writing| {
            pause_goal(writing, &paused, Some(UNDONE))
        });
        paused.await?;
        let undone = self.undo.undo(envelope, item_id).await?;
        // What they allowed was for the conversation that is gone.
        (self.permissions).forget_allowed(&target.task_id, &target.thread_id);
        Ok(undone)
    }
}
