//! Whose a plan that waits to start is (packages/runtime/src/workflow/plans/theirs.ts): the person's, held for them or as
//! they changed it, which no proposal of a tool replaces and no tool starts; or a tool's own, which it proposed to start at
//! once and never did, as where Althar stopped in between or its run couldn't be made, and which nobody holds.

use althar_record::Writing;
use althar_record::rusqlite::{Connection, Row};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, Instance, ReadError};

/// A task's plan waiting to start that is the person's now, which a proposal wasn't to replace, nor a tool to start: held for
/// them, or changed by them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theirs {
    pub held: bool,
}

/// Whether a plan, over a row called `p`, was held by anyone but Althar itself, or changed by anyone but Althar's own, since
/// it was proposed; the coordinator is bound as the second value, Althar as the third.
const TOUCHED: &str = "EXISTS (SELECT 1 FROM record_events e WHERE e.aggregate_type = 'task_plan' AND e.aggregate_id = p.id
    AND (e.type = 'task_plan.changed' AND e.actor_id NOT IN (?2, ?3)
      OR e.type = 'task_plan.held' AND e.actor_id <> ?3))";

/// Whether a tool proposed the plan `p` to start at once.
const AT_ONCE: &str = "EXISTS (SELECT 1 FROM record_events o WHERE o.aggregate_type = 'task_plan' AND o.aggregate_id = p.id
    AND o.type = 'task_plan.proposed' AND json_extract(o.payload, '$.atOnce') = 1)";

/// Which plan is asked about: the one a task has waiting, or one by its id.
#[derive(Clone, Copy)]
pub(super) enum Which<'a> {
    OfTask(&'a str),
    Plan(&'a str),
}

/// The plan waiting to start, where it is the person's now.
pub(super) fn theirs(
    writing: &Writing<'_>,
    which: Which<'_>,
    instance: &Instance,
) -> Result<Option<Theirs>, ActError> {
    let (column, id) = match which {
        Which::OfTask(id) => ("task_id", id),
        Which::Plan(id) => ("id", id),
    };
    let sql = format!(
        "SELECT p.starts_at IS NULL FROM task_plans p WHERE p.{column} = ?1 AND p.state = 'proposed'
           AND ({TOUCHED} OR p.starts_at IS NULL AND NOT {AT_ONCE})
         LIMIT 1"
    );
    let by = [id, &instance.coordinator_id, &instance.system_id];
    let read = |row: &Row<'_>| Ok(Theirs { held: row.get(0)? });
    writing.read(|connection| first(connection, &sql, by, read).map_err(ActError::from))
}

/// Whether the task has a plan held for the person.
pub fn held_for_them(
    connection: &Connection,
    task_id: &str,
    instance: &Instance,
) -> Result<bool, ReadError> {
    let sql = format!(
        "SELECT 1 FROM task_plans p WHERE p.task_id = ?1 AND p.state = 'proposed' AND p.starts_at IS NULL
           AND ({TOUCHED} OR NOT {AT_ONCE})"
    );
    let by = [task_id, &instance.coordinator_id, &instance.system_id];
    Ok(first(connection, &sql, by, |_| Ok(()))?.is_some())
}
