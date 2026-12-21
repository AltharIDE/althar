//! A task's steps as its card and its header show them (`shared/tasks/steps.ts`): the plan's steps, less any it skips,
//! and the one it is on.
//!
//! Not ported: `trackFor`, which makes the kit's `TrackItem`s (`trackOf`), and `stepText.stopped`, the kit's word, both
//! until the kit is a dependency; the pure parts they stand on are here.

use althar_contract::{PlanStep, PlanStepKey, SettingChangerKind, TaskStopped, TaskStoppedBy};
use althar_words::words;

/// A reason as it follows who stopped a task: its first letter as written, no full stop of its own.
fn reason_of(why: Option<&str>) -> String {
    let said = why.unwrap_or("").trim();
    said.strip_suffix('.').unwrap_or(said).to_string()
}

/// What stopped a task, as its card says it: its work folded into another task, where it was; else who stopped it (the
/// person, the coordinator, a lead by its task, Althar) and the reason they gave; else what its lead's turn ended in.
/// None where nothing says.
pub fn stopped_words(stopped: Option<&TaskStopped>) -> Option<String> {
    let stopped = stopped?;
    let text = words().app.shared.steps;
    if let Some(into) = &stopped.into {
        return Some(text.folded(&into.title));
    }
    let who = text.stopped_by_who;
    let by_who = stopped.who;
    let by = if by_who == Some(SettingChangerKind::Lead) {
        Some(match &stopped.lead {
            None => who.a_lead.to_string(),
            Some(lead) => who.lead(&lead.title),
        })
    } else if by_who == Some(SettingChangerKind::Coordinator) {
        Some(who.coordinator.to_string())
    } else if by_who == Some(SettingChangerKind::Person)
        && !matches!(
            stopped.by,
            Some(TaskStoppedBy::Declined | TaskStoppedBy::Interrupted)
        )
    {
        Some(who.person.to_string())
    } else {
        stopped.by.map(|by| match by {
            TaskStoppedBy::Declined => text.stopped_by.declined.to_string(),
            TaskStoppedBy::Interrupted => text.stopped_by.interrupted.to_string(),
            TaskStoppedBy::Althar => text.stopped_by.althar.to_string(),
        })
    }?;
    let why = reason_of(stopped.why.as_deref());
    Some(if why.is_empty() {
        by
    } else {
        text.because(&by, &why)
    })
}

/// Whether a stopped task's work went on in another: settled in all but name, its card a quiet row.
pub fn is_folded(stopped: Option<&TaskStopped>) -> bool {
    stopped.is_some_and(|stopped| stopped.into.is_some())
}

/// What it does while on a step, in a word; on `publish` with its Ship past its push, the stop it is at.
pub fn step_now(step: Option<&str>, ship_at: Option<&str>) -> Option<&'static str> {
    let step = step?;
    let text = words().app.shared.steps;
    if step == "publish" {
        match ship_at {
            Some("ready") => return Some(text.ship_at.ready),
            Some("merge") => return Some(text.ship_at.merge),
            _ => {}
        }
    }
    text.now.get(step)
}

/// Whether a step comes after the plan's steps: a conflict round's, the checks of a change, its commits going up, or its
/// merge.
pub fn after_steps(step: Option<&str>) -> bool {
    matches!(
        step,
        Some("conflict" | "checks" | "checks_running" | "pushing" | "merging" | "merge_queue")
    )
}

/// Whether no agent is on a task's step, as Althar or its code host is: its checks run on the host, its commits go up,
/// or its pull request is merged or waits in its merge queue.
pub fn is_automated_step(step: Option<&str>) -> bool {
    matches!(
        step,
        Some("checks_running" | "pushing" | "merging" | "merge_queue")
    )
}

/// The names of the steps it takes: on a round of work after its plan, its lead's follow-up in place of Implement.
pub fn step_names(steps: &[PlanStep], follow_up: bool) -> Vec<&'static str> {
    let text = words().app.shared.steps;
    steps
        .iter()
        .filter(|step| !step.skipped)
        .map(|step| match step.key {
            PlanStepKey::Implement if follow_up => text.follow_up,
            PlanStepKey::Implement => text.label.implement,
            PlanStepKey::Review => text.label.review,
        })
        .collect()
}

/// Which of those it is on, from the step's key: settling a review's findings, and what follows, are part of the review;
/// a conflict round's is the last.
pub fn step_index(names: &[&str], step: Option<&str>) -> usize {
    match step {
        None | Some("implement") => 0,
        step if after_steps(step) => names.len().saturating_sub(1),
        _ => names
            .iter()
            .position(|name| *name == words().app.shared.steps.label.review)
            .unwrap_or(0),
    }
}
