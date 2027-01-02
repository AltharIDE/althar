//! The person moves a row of Up next (`upNextMove`, packages/runtime/src/workflow/busy/upNextMoves.ts; ADR-065): what continues
//! and the line are one order, either going anywhere in it; a plan waiting to start starts as it is moved, at the place it was
//! put.

use althar_record::sql;
use althar_rt_sessions::sessions::Sessions;
use althar_rt_store::reads::{first, rows};
use althar_rt_store::{ActError, Lane};

use super::{On, Plans};
use crate::runs::admission::Begun;

/// What became of a move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    /// Its row was put there.
    Row,
    /// Its plan started where it was put.
    Started,
    /// It isn't one Up next orders.
    None,
}

impl Plans {
    /// Moves a task's row of Up next to a place, from 0.
    pub async fn move_to(&self, task_id: &str, to: i64, actor_id: &str) -> Result<Moved, ActError> {
        if self.puts(task_id, to, false).await? {
            return Ok(Moved::Row);
        }
        let task = task_id.to_owned();
        let plan = self.0.reads.run(Lane::Interactive, move |connection| {
            let plan = "SELECT id FROM task_plans WHERE task_id = ?1 AND state = 'proposed' ORDER BY proposed_at DESC LIMIT 1";
            first(connection, plan, [&task], |row| row.get::<_, String>(0))
        });
        let Some(plan) = plan.await? else {
            return Ok(Moved::None);
        };
        // Put first, so its first step stands there as soon as it waits for a place; one that doesn't start leaves no place
        // behind.
        self.puts(task_id, to, true).await?;
        let started = self.start(&plan, actor_id, On::AsPlaced).await;
        if matches!(started, Ok(Some(Begun::Waiting))) {
            return Ok(Moved::Started);
        }
        // Started at once, a place free, or not at all: it waits nowhere, so where it was put goes.
        let task = task_id.to_owned();
        let unplaced = self.0.ledger.write(None, move |writing| {
            let unplace =
                sql!("UPDATE tasks SET line_at = NULL WHERE id = ?1 AND line_at IS NOT NULL");
            writing.run(unplace, [&task])?;
            Ok::<_, ActError>(())
        });
        let unplaced = unplaced.await;
        let started = started?;
        unplaced?;
        Ok(started.map_or(Moved::None, |_| Moved::Started))
    }

    /// Lets go of the turns Althar asked of a task's lead or reviewer that wait for a place among the agents at work
    /// (`cancelWaitingTurn`): the task leaves Up next, and what each would have said is noted, for its agent to read with its
    /// next turn. How many threads let go.
    pub async fn lets_turns_go(
        &self,
        sessions: &Sessions,
        task_id: &str,
    ) -> Result<usize, ActError> {
        let task = task_id.to_owned();
        let waiting = self.0.reads.run(Lane::Interactive, move |connection| {
            let waiting =
                "SELECT id FROM threads WHERE task_id = ?1 AND waits_for_place IS NOT NULL
              AND coalesce(node_key, '') NOT LIKE 'helper:%'";
            rows(connection, waiting, [&task], |row| row.get::<_, String>(0))
        });
        // Noted first, so nothing that waits asks for a place again before it is let go.
        for thread in waiting.await? {
            sessions.note_queued(&thread).await?;
        }
        Ok(self.0.busy.let_go(task_id).await?.len())
    }

    async fn puts(&self, task_id: &str, to: i64, joining: bool) -> Result<bool, ActError> {
        let (busy, task) = (self.0.busy.clone(), task_id.to_owned());
        let put =
            move |writing: &althar_record::Writing<'_>| busy.move_to(writing, &task, to, joining);
        self.0.ledger.write(None, put).await
    }
}
