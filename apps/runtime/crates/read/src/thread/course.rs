//! What the person can do to a task as a whole, from where it stands (`standingOf` and `actionsOf`,
//! packages/runtime/src/workflow/tasks/tasks.ts).

use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;

use super::held::HeldSessions;

/// Where a task stands, as far as its course goes.
#[derive(Clone, Debug, Default)]
pub struct Course {
    pub state: String,
    /// Its plan still waiting to start.
    pub plan_id: Option<String>,
    /// Its latest run's state.
    pub run_state: Option<String>,
    /// An agent is on one of its threads, or starting.
    pub working: bool,
    /// One of them is mid-turn, or starting: not only there, between turns.
    pub busy: bool,
}

pub fn course(
    connection: &Connection,
    task_id: &str,
    held: &dyn HeldSessions,
) -> Result<Option<Course>, ReadError> {
    let found: Option<(Course, i64)> = first(
        connection,
        "SELECT k.state,
        (SELECT id FROM task_plans WHERE task_id = k.id AND state = 'proposed' ORDER BY proposed_at DESC LIMIT 1) AS plan_id,
        (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run_state,
        -- An agent on its way: starting, its lead about to be asked about a conflict once it has a place, or a turn of
        -- its lead or reviewer waiting for one.
        (SELECT count(*) FROM provider_sessions s JOIN threads h ON h.id = s.thread_id
          WHERE h.task_id = k.id AND s.state = 'starting')
        + (SELECT count(*) FROM conflict_resolutions c WHERE c.task_id = k.id AND c.state = 'resolving' AND c.waiting IS NOT NULL)
        + (SELECT count(*) FROM threads h WHERE h.task_id = k.id AND h.waits_for_place IS NOT NULL)
          AS starting
      FROM tasks k WHERE k.id = ?1",
        [task_id],
        |row| {
            let course = Course {
                state: row.get(0)?,
                plan_id: row.get(1)?,
                run_state: row.get(2)?,
                ..Course::default()
            };
            Ok((course, row.get(3)?))
        },
    )?;
    let Some((course, starting)) = found else {
        return Ok(None);
    };
    let threads: Vec<String> = rows(
        connection,
        "SELECT id FROM threads WHERE task_id = ?1",
        [task_id],
        |row| row.get(0),
    )?;
    let live: Vec<_> = threads
        .iter()
        .filter_map(|thread| held.on(thread))
        .collect();
    Ok(Some(Course {
        working: starting > 0 || !live.is_empty(),
        busy: starting > 0 || live.iter().any(|held| held.turn_running),
        ..course
    }))
}

impl Course {
    /// What applies where it stands, in its menu's order. Abandoned, reopening. Merged, nothing, but leaving out commits
    /// after its pull requests that are in none yet (`unshipped`), once nothing is at work on it; an open task whose pull
    /// requests all merged (`merged`) leaves them out the same way. Otherwise abandoning, always; starting its plan while it
    /// waits to start; stopping while its run runs or an agent is on it; resuming while its run is suspended. Leaving out
    /// stands in for abandoning, never beside it.
    pub fn actions(&self, unshipped: bool, merged: bool) -> Vec<&'static str> {
        let run = self.run_state.as_deref();
        // Not while a round of work, or an agent's turn, may still add to them.
        let leaves = unshipped && run != Some("running") && !self.busy;
        match self.state.as_str() {
            "done" => leaves.then_some("leaveOut").into_iter().collect(),
            "abandoned" => vec!["reopen"],
            _ => {
                let leave = if leaves && merged {
                    "leaveOut"
                } else {
                    "abandon"
                };
                [
                    (self.plan_id.is_some(), "start"),
                    (run == Some("running") || self.working, "stop"),
                    (run == Some("suspended"), "resume"),
                    // Merged, with only commits after it to settle, it stays merged.
                    (true, leave),
                ]
                .into_iter()
                .filter_map(|(applies, action)| applies.then_some(action))
                .collect()
            }
        }
    }
}
