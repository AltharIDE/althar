//! What the person says of one task over its project's rules: whether its lead resolves its pull requests' conflicts
//! (packages/runtime/src/workflow/changes/changes.ts, `setResolveConflicts`).

use althar_domain::AggregateType;
use althar_record::json::Json;
use althar_record::{Envelope, Fact, Writing, fields, set};
use althar_rt_place::policy::revisions::Reviser;
use althar_rt_store::ActError;
use althar_rt_store::cards::touch_card;
use althar_rt_store::reads::first;

/// The task's own say on its lead resolving conflicts, or none for its project's. Whether it is newly on, so what conflicts now
/// is to be resolved (`Changes::resolves_conflicts`).
pub fn resolve_conflicts(
    writing: &Writing<'_>,
    by: &Reviser<'_>,
    envelope: &Envelope,
    task_id: &str,
    resolves: Option<bool>,
) -> Result<bool, ActError> {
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
        return Ok(false);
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
    Ok(!rules.resolves_conflicts_for(was) && rules.resolves_conflicts_for(resolves))
}
