//! Who leads a task (`teamLeadsOf`, packages/runtime/src/sessions/teamLead.ts): who last did, and who does from the next
//! turn: the choice made on its session, an explicit newer change to the team, or the last lead that actually started. No
//! session runs here, whose own choice would come before its record's.

use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use rusqlite::Connection;
use serde_json::{Value, json};

use crate::json::{parse, text};

pub struct Leads {
    /// The last lead that started, as a step of the plan; none before one did.
    pub current: Option<Value>,
    pub next: Value,
}

struct Lead {
    id: String,
    step: Value,
    chosen_at: Option<String>,
    chosen: Option<i64>,
}

/// The latest choice made on a session of who leads next.
struct Choice {
    sequence: i64,
    at: String,
    resolved: bool,
    explicit: bool,
    pending: Option<String>,
    chosen: Option<String>,
    /// The latest that named one.
    named: Option<i64>,
    named_at: Option<String>,
}

fn step(agent: &str, model: &Value, effort: &Value) -> Value {
    let mut step = json!({ "key": "implement", "agentId": agent, "model": model });
    if !effort.is_null() {
        step["effort"] = effort.clone();
    }
    step["skipped"] = false.into();
    step
}

/// `planned` is the plan's own lead, `changed_at` when the plan last named one.
pub fn leads(
    connection: &Connection,
    thread_id: &str,
    planned: &Value,
    changed_at: Option<&str>,
) -> Result<Leads, ReadError> {
    let actual = first(
        connection,
        "SELECT s.id, s.agent_id, s.model, s.effort,
        max(s.started_at, coalesce((SELECT max(f.occurred_at) FROM record_events f
          WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND (f.type IN ('provider_session.model_changed', 'provider_session.effort_changed')
              OR (f.type = 'provider_session.lead_choice_changed' AND json_extract(f.payload, '$.resolved') = 1))),
          s.started_at)) AS chosen_at,
        (SELECT max(f.sequence) FROM record_events f
          WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id
            AND (f.type IN ('provider_session.starting', 'provider_session.model_changed', 'provider_session.effort_changed')
              OR (f.type = 'provider_session.lead_choice_changed' AND json_extract(f.payload, '$.resolved') = 1))) AS chosen_sequence
      FROM provider_sessions s WHERE s.thread_id = ?1
        AND EXISTS (SELECT 1 FROM record_events f
          WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id AND f.type = 'provider_session.active')
      ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session'
        AND f.aggregate_id = s.id AND f.type = 'provider_session.starting') DESC, s.started_at DESC, s.rowid DESC LIMIT 1",
        [thread_id],
        |row| {
            let (model, effort): (Option<String>, Option<String>) = (row.get(2)?, row.get(3)?);
            Ok(Lead {
                id: row.get(0)?,
                step: step(&row.get::<_, String>(1)?, &model.into(), &effort.into()),
                chosen_at: row.get(4)?,
                chosen: row.get(5)?,
            })
        },
    )?;
    let Some(actual) = actual else {
        return Ok(Leads {
            current: None,
            next: planned.clone(),
        });
    };
    let choice = choice_of(connection, &actual.id)?;
    let plan_choice: Option<Option<i64>> = first(
        connection,
        "SELECT max(f.sequence) AS sequence FROM record_events f JOIN task_plans p ON p.id = f.aggregate_id
      JOIN threads t ON t.task_id = p.task_id
      WHERE t.id = ?1 AND f.aggregate_type = 'task_plan'
        AND p.id = (SELECT id FROM task_plans WHERE task_id = t.task_id AND state IN ('proposed', 'accepted')
          ORDER BY proposed_at DESC, rowid DESC LIMIT 1)
        AND ((f.type = 'task_plan.changed' AND json_extract(f.payload, '$.leadChanged') = ?2)
          OR (f.type = 'task_plan.proposed' AND p.proposed_at = ?2))",
        (thread_id, changed_at.unwrap_or_default()),
        |row| row.get(0),
    )?;
    // An acknowledgement can belong to an earlier pick. An unresolved choice survives it; only that choice's resolved clear,
    // or a new session started, takes it out of the team.
    let pending = choice
        .as_ref()
        .filter(|choice| !choice.resolved)
        .and_then(|choice| {
            let kept = parse(choice.pending.as_ref().or(choice.chosen.as_ref())?);
            let (sequence, at) = if choice.pending.is_none() {
                (choice.named, choice.named_at.clone())
            } else {
                (Some(choice.sequence), Some(choice.at.clone()))
            };
            let unresolved = choice.pending.is_some() || !choice.explicit;
            (unresolved || sequence.unwrap_or(0) >= actual.chosen.unwrap_or(0))
                .then_some((kept, sequence, at))
        });
    let (session, sequence, at) = match pending {
        None => (actual.step.clone(), actual.chosen, actual.chosen_at.clone()),
        Some((kept, sequence, at)) => {
            let agent = text(&kept, "agentId");
            let same = agent == text(&actual.step, "agentId");
            let or_its = |key: &str| {
                let own = kept.get(key).filter(|one| !one.is_null());
                own.or_else(|| actual.step.get(key).filter(|_| same))
                    .cloned()
                    .unwrap_or_default()
            };
            (
                step(agent, &or_its("model"), &or_its("effort")),
                sequence,
                at,
            )
        }
    };
    // New choices are ordered by the record, even on one clock tick. Older plans without that marker retain their time.
    let newer_plan = match (plan_choice.flatten(), sequence) {
        (Some(plan), Some(session)) => plan > session,
        _ => changed_at.is_some_and(|changed| {
            at.or(actual.chosen_at)
                .is_none_or(|at| changed > at.as_str())
        }),
    };
    let next = if newer_plan {
        let part = |key: &str| planned.get(key).cloned().unwrap_or_default();
        step(text(planned, "agentId"), &part("model"), &part("effort"))
    } else {
        session
    };
    Ok(Leads {
        current: Some(actual.step),
        next,
    })
}

fn choice_of(connection: &Connection, session_id: &str) -> Result<Option<Choice>, ReadError> {
    first(
        connection,
        "SELECT f.sequence, f.occurred_at, coalesce(json_extract(f.payload, '$.resolved') = 1, 0) AS resolved,
        (json_extract(f.payload, '$.choice') IS NOT NULL) AS explicit_choice,
        json_extract(f.payload, '$.nextLead') AS pending,
        coalesce(json_extract(f.payload, '$.choice'),
          (SELECT json_extract(prior.payload, '$.choice') FROM record_events prior
            WHERE prior.aggregate_type = 'provider_session' AND prior.aggregate_id = ?1
              AND prior.type = 'provider_session.lead_choice_changed' AND json_extract(prior.payload, '$.choice') IS NOT NULL
            ORDER BY prior.sequence DESC LIMIT 1)) AS chosen,
        (SELECT max(prior.sequence) FROM record_events prior WHERE prior.aggregate_type = 'provider_session'
          AND prior.aggregate_id = ?1 AND prior.type = 'provider_session.lead_choice_changed'
          AND json_extract(prior.payload, '$.choice') IS NOT NULL) AS choice_sequence,
        (SELECT prior.occurred_at FROM record_events prior WHERE prior.aggregate_type = 'provider_session'
          AND prior.aggregate_id = ?1 AND prior.type = 'provider_session.lead_choice_changed'
          AND json_extract(prior.payload, '$.choice') IS NOT NULL ORDER BY prior.sequence DESC LIMIT 1) AS choice_at
      FROM record_events f WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = ?1
        AND f.type = 'provider_session.lead_choice_changed' ORDER BY f.sequence DESC LIMIT 1",
        [session_id],
        |row| {
            Ok(Choice {
                sequence: row.get(0)?,
                at: row.get(1)?,
                resolved: row.get(2)?,
                explicit: row.get(3)?,
                pending: row.get(4)?,
                chosen: row.get(5)?,
                named: row.get(6)?,
                named_at: row.get(7)?,
            })
        },
    )
}
