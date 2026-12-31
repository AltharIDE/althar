//! What the person says of one task over its project's rules: whether its lead resolves its pull requests' conflicts
//! (packages/runtime/src/workflow/changes/changes.ts, `setResolveConflicts`).

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;

/// The task's own say on its lead resolving conflicts, or none for its project's. Newly on, what conflicts now is resolved
/// at once, which its lead does: refused for now where the task has work of its own that could.
pub fn resolve_conflicts(
    writing: &Writing<'_>,
    by: &Reviser<'_>,
    envelope: &Envelope,
    task_id: &str,
    resolves: Option<bool>,
) -> Result<(), ActError> {
    let found: Option<(String, Option<bool>)> = writing.read(|connection| {
        first(
            connection,
            "SELECT project_id, resolve_conflicts FROM tasks WHERE id = ?1",
            [task_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(ActError::from)
    })?;
    let (project_id, was) = found.ok_or_else(|| ActError::not_found("task", task_id))?;
    if was == resolves {
        return Ok(());
    }
    let rules = by.current(writing, &project_id)?.rules;
    let revision = writing.change(task_id, &set!("tasks"; "resolve_conflicts" => resolves))?;
    writing.record(&Fact {
        project_id: Some(&project_id),
        aggregate_type: AggregateType::Task,
        aggregate_id: task_id,
        revision,
        kind: "task.conflicts_set",
        payload: fields! { "resolveConflicts" => resolves.map_or(Json::Null, Json::from) },
        actor_id: &envelope.actor_id,
        command_id: Some(&envelope.command_id),
    })?;
    touch_card(writing, task_id)?;
    if !rules.resolves_conflicts_for(was) && rules.resolves_conflicts_for(resolves) {
        let works = writing.read(|connection| {
            let sql = "SELECT 1 FROM tasks k JOIN folders f ON f.task_id = k.id AND f.access = 'write' AND f.state <> 'cleaned'
                WHERE k.id = ?1 AND k.state = 'open'";
            Ok::<_, ActError>(first(connection, sql, [task_id], |_| Ok(()))?.is_some())
        })?;
        if works {
            return Err(ActError::owed("a lead resolving what conflicts now"));
        }
    }
    Ok(())
}
