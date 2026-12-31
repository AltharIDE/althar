//! An aside cleared before it began (`holdingAside`, packages/runtime/src/workflow/tasks/tasks.ts; ADR-091): its first step
//! held for its checkout, its card asking the person about their changes or their branch there, or waiting, as they chose.
//! Clearing it, or settling it as Done, would throw away work the person never saw start (DEV-322).

use althar_rt_store::items::{At, add_item};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Lane, content};

use super::Plans;
use crate::course::shelves::shelve;

impl Plans {
    /// Holds an aside that hasn't begun, what it asked withdrawn, and puts it on the board, Up next, where it starts when the
    /// person starts it. By its plan's own Hold, as its row there would be: its run is taken back, unless it began meanwhile.
    /// Whether it was held so.
    pub async fn hold_aside(&self, task_id: &str, actor_id: &str) -> Result<bool, ActError> {
        let id = task_id.to_owned();
        let waiting = self.0.reads.run(Lane::Interactive, move |connection| {
            let waiting = "SELECT p.id, k.project_id, h.id FROM tasks k
                JOIN runs r ON r.task_id = k.id AND r.state = 'running'
                JOIN task_plans p ON p.id = r.plan_id AND p.state = 'accepted'
                JOIN threads h ON h.task_id = k.id AND h.kind = 'task'
                WHERE k.id = ?1 AND k.shelf = 'scratch' AND k.state IN ('draft', 'open')
                  AND EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id
                    JOIN node_attempts a ON a.node_id = n.id
                    WHERE e.run_id = r.id AND a.state = 'held' AND a.hold_reason = 'checkout')";
            first(connection, waiting, [id], |row| {
                let at = At::of(&row.get::<_, String>(1)?, &row.get::<_, String>(2)?);
                Ok((row.get::<_, String>(0)?, at))
            })
        });
        let Some((plan_id, at)) = waiting.await? else {
            return Ok(false);
        };
        if !self.hold(&plan_id, actor_id).await? {
            return Ok(false);
        }
        let (id, by) = (task_id.to_owned(), actor_id.to_owned());
        let shelving = move |writing: &althar_record::Writing<'_>| {
            shelve(writing, &id, false, &by)?;
            let said = content!(Notice;
                "source" => "runtime",
                "severity" => "info",
                "title" => "Held, Up next on the board",
                "description" => "It starts when you start it.",
            );
            add_item(writing, &at, &said).map(drop)
        };
        self.0.ledger.write(None, shelving).await?;
        Ok(true)
    }
}
