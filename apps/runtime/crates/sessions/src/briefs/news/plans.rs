//! News of plans and tasks: what the person did with a plan, a quick task made a change, and what they answered on a card
//! asking to move a task on.

use althar_record::rusqlite::params;
use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::{PlanParameters, PlanStep, TaskEnd};
use althar_rt_store::reads::{first, rows};
use serde::Deserialize;

use super::{ModelNames, Since, each_once, effort_words, end_words, read_json, team_of, text};

struct Heard {
    plan_id: String,
    kind: String,
    actor_id: String,
}

struct Plan {
    state: String,
    starts_at: Option<String>,
    parameters: String,
    slug: String,
    title: String,
    task_state: String,
}

fn parameters(kept: &str) -> Result<PlanParameters, ReadError> {
    serde_json::from_str(kept).map_err(|error| ReadError::unreadable("a plan's parameters", error))
}

/// Who does a plan's steps; each step's effort too where it isn't what the other plan gives it, as its ending is said only
/// where it changed.
fn team(models: &ModelNames, plan: &PlanParameters, other: &PlanParameters) -> String {
    team_of(plan, |step| {
        let was = other.steps.iter().find(|one| one.key == step.key);
        let named = models.of_step(step);
        if was.and_then(|was| was.effort.as_ref()) == step.effort.as_ref() {
            named
        } else {
            format!("{named} ({})", effort_words(step))
        }
    })
}

/// What the person changed of a plan: what it was as it was proposed, and what it is.
fn changes(
    since: Since<'_>,
    models: &ModelNames,
    plan_id: &str,
    now: &PlanParameters,
) -> Result<String, ReadError> {
    let proposed: Option<(String, String)> = first(
        since.connection,
        "SELECT payload, actor_id FROM record_events WHERE aggregate_id = ?1 AND type = 'task_plan.proposed'",
        [plan_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    // Every plan is recorded as it is proposed: what it was then.
    let before = match &proposed {
        Some((payload, _)) => parameters(payload)?,
        None => now.clone(),
    };
    let own =
        (proposed.as_ref()).is_some_and(|(_, actor_id)| *actor_id == since.instance.coordinator_id);
    let was = if own { "you proposed" } else { "it was" };
    let ends = |end: Option<TaskEnd>| {
        if before.end == now.end {
            String::new()
        } else {
            format!(", and {}", end_words(end))
        }
    };
    let (team_before, ends_before) = (team(models, &before, now), ends(before.end));
    let (team_now, ends_now) = (team(models, now, &before), ends(now.end));
    Ok(format!(
        "The person changed its plan: {was} {team_before}{ends_before}. Now {team_now}{ends_now}."
    ))
}

/// The plans the person changed, held, started or declined, or whose time came, each as it now stands.
pub(super) fn changed(since: Since<'_>, models: &ModelNames) -> Result<Vec<String>, ReadError> {
    let events = rows(
        since.connection,
        "SELECT aggregate_id AS plan_id, type, actor_id FROM record_events
      WHERE project_id = ?1 AND aggregate_type = 'task_plan' AND sequence > ?2
        AND type IN ('task_plan.changed', 'task_plan.held', 'task_plan.accepted', 'task_plan.declined')
      ORDER BY sequence",
        params![since.project_id, since.sequence],
        |row| {
            Ok(Heard {
                plan_id: row.get(0)?,
                kind: row.get(1)?,
                actor_id: row.get(2)?,
            })
        },
    )?;
    let mut lines = Vec::new();
    for plan_id in each_once(events.iter().map(|event| event.plan_id.as_str())) {
        let plan = first(
            since.connection,
            "SELECT p.state, p.starts_at, p.parameters, k.slug, k.title, k.state AS task_state
        FROM task_plans p JOIN tasks k ON k.id = p.task_id WHERE p.id = ?1",
            [plan_id],
            |row| {
                Ok(Plan {
                    state: row.get(0)?,
                    starts_at: row.get(1)?,
                    parameters: row.get(2)?,
                    slug: row.get(3)?,
                    title: row.get(4)?,
                    task_state: row.get(5)?,
                })
            },
        )?;
        // A plan replaced since by another of the task's is told by the newer one.
        let Some(plan) = plan.filter(|plan| plan.state != "replaced") else {
            continue;
        };
        let now = parameters(&plan.parameters)?;
        // An aside the person started is theirs, beside its conversation: nothing of it is the coordinator's news.
        if now.aside {
            continue;
        }
        let mut said = Vec::new();
        let theirs = events.iter().any(|event| {
            event.plan_id == plan_id
                && event.kind == "task_plan.changed"
                && event.actor_id != since.instance.coordinator_id
        });
        if theirs {
            said.push(changes(since, models, plan_id, &now)?);
        }
        let stands = match (plan.state.as_str(), plan.task_state.as_str()) {
            ("accepted", "done") => Some("It has started and is done."),
            ("accepted", "abandoned") => Some("It started, and the person abandoned it."),
            ("accepted", _) => Some("It has started."),
            ("declined", _) => Some("It was declined: it won’t run."),
            ("proposed", _) if plan.starts_at.is_none() => {
                Some("The person is holding it: it waits until they start it.")
            }
            _ => None,
        };
        said.extend(stands.map(str::to_owned));
        if !said.is_empty() {
            lines.push(format!(
                "- {} ({}): {}",
                plan.slug,
                plan.title,
                said.join(" ")
            ));
        }
    }
    Ok(lines)
}

/// The quick tasks made changes, as the person asked their leads (make_it_a_change): a line for each, with what it is called
/// now and was called, who reviews it, and how it ends.
pub(super) fn made(since: Since<'_>, models: &ModelNames) -> Result<Vec<String>, ReadError> {
    #[derive(Deserialize)]
    struct Made {
        #[serde(default)]
        was: Option<String>,
        #[serde(default)]
        review: Option<PlanStep>,
        #[serde(default)]
        end: Option<TaskEnd>,
    }
    let events = events_of(since, "task.made_change")?;
    let lines = events.into_iter().map(|(payload, slug, title)| {
        let made: Made = serde_json::from_str(&payload)
            .map_err(|error| ReadError::unreadable("a task made a change", error))?;
        let was = (made.was.filter(|was| *was != title))
            .map_or_else(String::new, |was| format!(" (it was “{was}”)"));
        let who = made.review.map_or_else(
            || "no review".to_owned(),
            |review| format!("{} reviews it", models.of_step(&review)),
        );
        Ok(format!("- {slug} ({title}){was}: the person asked its lead to make this quick task a change, and it is \
            one now: {who}, and {}.", end_words(made.end)))
    });
    lines.collect()
}

/// A task's events of a kind: each one's payload, and its task's slug and title.
fn events_of(since: Since<'_>, kind: &str) -> Result<Vec<(String, String, String)>, ReadError> {
    rows(
        since.connection,
        "SELECT e.payload, k.slug, k.title FROM record_events e JOIN tasks k ON k.id = e.aggregate_id
      WHERE e.project_id = ?1 AND e.aggregate_type = 'task' AND e.sequence > ?2 AND e.type = ?3
      ORDER BY e.sequence",
        params![since.project_id, since.sequence, kind],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )
}

/// What the coordinator asked of a task, in the words the person's answer is told in.
fn asked_words(asked: &str) -> &str {
    match asked {
        "stop_turn" => "stop the lead’s turn on",
        "done" => "mark done",
        "keep" => "keep for later",
        "merge_here" => "accept, merging here,",
        "push_here" => "push what merged here of",
        "as_is" => "accept as it is",
        "skip_review" => "skip the review of",
        "again" => "try the stuck step again on",
        "hand_on" => "hand on the stuck step of",
        // stop, hold, restart and discard are said as they are.
        asked => asked,
    }
}

/// What the person answered on the coordinator's cards asking to stop, hold, restart or settle a task.
pub(super) fn asked(since: Since<'_>) -> Result<Vec<String>, ReadError> {
    let events = events_of(since, "task.ask_answered")?;
    let lines = events.into_iter().map(|(payload, slug, _)| {
        let answer = read_json("an answered ask", &payload)?;
        let field = |key: &str| text(&answer, key);
        let asked = format!("{} {slug}", asked_words(field("move").unwrap_or_default()));
        let said = field("said");
        Ok(match field("state") {
            Some("done") => format!(
                "- The person pressed your card to {asked}: {}",
                said.unwrap_or("done")
            ),
            Some("moot") => format!(
                "- The person pressed your card to {asked}, but there was nothing to do: {}",
                said.unwrap_or_default()
            ),
            _ => format!("- The person said not now to your card to {asked}: it stays as it was."),
        })
    });
    lines.collect()
}
