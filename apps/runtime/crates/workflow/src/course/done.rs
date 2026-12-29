//! Whether a finished task that isn't a change can be settled as Done now, and what its lead waits on that a press can't
//! settle (`doneable`, packages/runtime/src/workflow/tasks/tasks.ts).

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;

/// How a task stands to Done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ready {
    pub project_id: String,
    pub shelf: Option<String>,
    /// Its lead at a turn, one waiting to go to it, or none had yet.
    pub working: bool,
}

const DOING: &str = "WITH k AS (
      SELECT t.*,
        (coalesce((SELECT json_extract(qp.parameters, '$.here') = 1
            AND coalesce(json_extract(qp.parameters, '$.end'), '') NOT IN ('draft', 'ready', 'none')
          FROM task_plans qp WHERE qp.task_id = t.id AND qp.state IN ('proposed', 'accepted') ORDER BY qp.proposed_at DESC LIMIT 1), 0) = 1
          AND NOT EXISTS (SELECT 1 FROM external_links ql WHERE ql.task_id = t.id AND ql.kind = 'change')) AS quick,
        (EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = t.id AND ad.state = 'posted')
          AND NOT EXISTS (SELECT 1 FROM review_drafts ad WHERE ad.task_id = t.id
            AND ad.state IN ('pending', 'posting', 'failed', 'uncertain'))) AS answered,
        (EXISTS (SELECT 1 FROM external_links ul WHERE ul.task_id = t.id AND ul.kind = 'review')
          AND NOT EXISTS (SELECT 1 FROM folders uw WHERE uw.task_id = t.id AND uw.access = 'write' AND uw.state <> 'cleaned')
          AND NOT EXISTS (SELECT 1 FROM review_drafts ud WHERE ud.task_id = t.id)) AS undrafted
      FROM tasks t WHERE t.id = ?1
    )
    SELECT k.project_id, k.state, k.shelf,
      (SELECT state FROM runs WHERE task_id = k.id ORDER BY created_at DESC, rowid DESC LIMIT 1) AS run,
      k.quick, k.answered, k.undrafted,
      -- Its lead at a turn, one waiting to go to it, or none had yet: a review with nothing drafted may yet draft.
      (EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
        WHERE t.task_id = k.id AND t.kind = 'task' AND d.state IN ('pending', 'delivered'))
      OR NOT EXISTS (SELECT 1 FROM turn_deliveries d JOIN threads t ON t.id = d.thread_id
        WHERE t.task_id = k.id AND t.kind = 'task')) AS working,
      (SELECT count(*) FROM attention_requests a WHERE a.task_id = k.id AND a.state = 'open')
      + (SELECT count(*) FROM issue_drafts wd JOIN threads wt ON wt.id = wd.thread_id
          WHERE wt.task_id = k.id AND wd.state IN ('pending', 'failed', 'uncertain'))
      + (SELECT count(*) FROM issue_changes wc JOIN threads wct ON wct.id = wc.thread_id
          WHERE wct.task_id = k.id AND wc.proposed_by = 'lead' AND wc.state IN ('pending', 'failed'))
      + (SELECT count(*) FROM task_plans p WHERE p.task_id = k.id AND p.state = 'proposed') AS waits,
      (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change') AS pulls,
      (SELECT count(*) FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change' AND l.state IS NOT 'closed') AS live_pulls
    FROM k";

/// Whether a task can be settled as Done now: open, finished or its lead at work on it as the person told it, nothing
/// waiting on the person, and not a change that built something. A quick task, a review whose review was posted and that
/// its lead answered since, a review whose lead finished with nothing drafted to post, or a change whose lead built nothing
/// (`nothing_built`, as git says before the store is asked: it holds only while it has no pull request that isn't closed).
pub(super) fn doneable(
    connection: &Connection,
    task_id: &str,
    nothing_built: bool,
) -> Result<Option<Ready>, ReadError> {
    let found = first(connection, DOING, [task_id], |row| {
        let quick: bool = row.get(4)?;
        let answered: bool = row.get(5)?;
        let undrafted: bool = row.get(6)?;
        let working: bool = row.get(7)?;
        // Done settles a change whose lead built nothing as it is, opening and merging nothing. Only a change: a quick task
        // or a review has its own way to settle.
        let live_pulls: i64 = row.get(10)?;
        let empty = nothing_built && live_pulls == 0 && !quick && !answered;
        let open: bool = row.get::<_, String>(1)? == "open";
        let run: Option<String> = row.get(3)?;
        // Its round under way is its lead's, told by the person: it ends where it settled. A review has no round. A change
        // that built nothing is settled once its lead is done, not while its round runs: it may yet build something.
        let finished = match run.as_deref() {
            Some("succeeded") => true,
            Some("running") if !empty => true,
            _ => answered || (undrafted && !working),
        };
        // A change, or made one since, or a review with a draft to post: not one to settle as Done.
        let a_change = !(empty || quick || answered || undrafted);
        let pulls: i64 = row.get(9)?;
        let waits: i64 = row.get(8)?;
        let ready = open && finished && waits == 0 && (empty || pulls == 0) && !a_change;
        Ok(ready.then_some(Ready {
            project_id: row.get(0)?,
            shelf: row.get(2)?,
            working,
        }))
    })?;
    Ok(found.flatten())
}

/// Whether a task is an aside that hasn't begun: its first step held for its checkout, its card asking the person about it
/// or waiting. Clearing it would throw away work they never saw start, so it is held instead, which takes its run back.
pub(super) fn holds_for_checkout(
    connection: &Connection,
    task_id: &str,
) -> Result<bool, ReadError> {
    let waiting = first(
        connection,
        "SELECT 1 FROM tasks k
            JOIN runs r ON r.task_id = k.id AND r.state = 'running'
            JOIN task_plans p ON p.id = r.plan_id AND p.state = 'accepted'
            WHERE k.id = ?1 AND k.shelf = 'scratch' AND k.state IN ('draft', 'open')
              AND EXISTS (SELECT 1 FROM workflow_executions e JOIN nodes n ON n.execution_id = e.id
                JOIN node_attempts a ON a.node_id = n.id
                WHERE e.run_id = r.id AND a.state = 'held' AND a.hold_reason = 'checkout') LIMIT 1",
        [task_id],
        |_| Ok(()),
    )?;
    Ok(waiting.is_some())
}
