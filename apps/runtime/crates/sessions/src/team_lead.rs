//! Who leads a task from its next turn (packages/runtime/src/sessions/teamLead.ts): the live choice, an explicit newer
//! change to the team, or the last lead that actually started. A plan's stored steps describe what was chosen then;
//! switching its session need not rewrite that history.

use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use althar_rt_store::reads::{first, rows};

use crate::lead_choice::LeadChoice;

/// The runtime-owned session, rather than a replacement whose database row is still starting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldLead {
    pub session_id: String,
    /// The lead chosen on it for its next turn.
    pub next_lead: Option<LeadChoice>,
}

/// Who leads a task, as steps of its plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TeamLeads {
    /// The last lead that started; none before one did.
    pub current: Option<PlanStep>,
    pub next: PlanStep,
    /// The plan's newer lead is one the session on the thread was never told of, as a change cut short leaves it.
    pub untold: bool,
}

/// A session that has led the thread, with when its lead was last chosen.
struct Led {
    id: String,
    lead: LeadChoice,
    chosen_at: String,
    chosen: Option<i64>,
}

/// The latest word of who leads next on a session.
struct Choice {
    sequence: i64,
    at: String,
    resolved: bool,
    explicit: bool,
    pending: Option<String>,
    /// The latest lead it named, in it or before it, and when.
    chosen: Option<String>,
    named: Option<i64>,
    named_at: Option<String>,
}

fn led(connection: &Connection, thread_id: &str, held: &str) -> Result<Vec<Led>, ReadError> {
    rows(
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
        AND (s.id = ?2 OR EXISTS (SELECT 1 FROM record_events f
          WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = s.id AND f.type = 'provider_session.active'))
      ORDER BY (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'provider_session'
        AND f.aggregate_id = s.id AND f.type = 'provider_session.starting') DESC, s.started_at DESC, s.rowid DESC",
        [thread_id, held],
        |row| {
            Ok(Led {
                id: row.get(0)?,
                lead: LeadChoice {
                    agent_id: row.get(1)?,
                    model: row.get(2)?,
                    effort: row.get(3)?,
                },
                chosen_at: row.get(4)?,
                chosen: row.get(5)?,
            })
        },
    )
}

fn choice_on(connection: &Connection, session_id: &str) -> Result<Option<Choice>, ReadError> {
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

/// Where the record has the plan's own choice of lead, made at `changed_at`.
fn planned_at(
    connection: &Connection,
    thread_id: &str,
    changed_at: &str,
) -> Result<Option<i64>, ReadError> {
    let found: Option<Option<i64>> = first(
        connection,
        "SELECT max(f.sequence) AS sequence FROM record_events f JOIN task_plans p ON p.id = f.aggregate_id
      JOIN threads t ON t.task_id = p.task_id
      WHERE t.id = ?1 AND f.aggregate_type = 'task_plan'
        AND p.id = (SELECT id FROM task_plans WHERE task_id = t.task_id AND state IN ('proposed', 'accepted')
          ORDER BY proposed_at DESC, rowid DESC LIMIT 1)
        AND ((f.type = 'task_plan.changed' AND json_extract(f.payload, '$.leadChanged') = ?2)
          OR (f.type = 'task_plan.proposed' AND p.proposed_at = ?2))",
        [thread_id, changed_at],
        |row| row.get(0),
    )?;
    Ok(found.flatten())
}

pub(crate) fn as_step(lead: LeadChoice) -> PlanStep {
    PlanStep {
        key: StepKey::Implement,
        agent_id: lead.agent_id,
        model: lead.model,
        effort: lead.effort,
        skipped: false,
    }
}

/// Who leads the thread now and from its next turn. `planned` is the plan's own lead, `changed_at` when the plan last named
/// one, and `held` the session this runtime has on the thread.
pub fn team_leads_of(
    connection: &Connection,
    thread_id: &str,
    planned: PlanStep,
    changed_at: Option<&str>,
    held: Option<&HeldLead>,
) -> Result<TeamLeads, ReadError> {
    let held_id = held.map_or("", |held| held.session_id.as_str());
    let mut led = led(connection, thread_id, held_id)?;
    if led.is_empty() {
        return Ok(TeamLeads {
            current: None,
            next: planned,
            untold: false,
        });
    }
    // A replacement's row is kept before it connects. Until it takes over, the runtime's held session is the actual lead.
    let actual = led.iter().position(|one| one.id == held_id).unwrap_or(0);
    let actual = led.swap_remove(actual);
    let choice = choice_on(connection, &actual.id)?;
    let plan_choice = planned_at(connection, thread_id, changed_at.unwrap_or_default())?;
    let unsettled = choice.as_ref().filter(|choice| !choice.resolved);
    let pending = match (
        &choice,
        held.and_then(|held| held.next_lead.clone()),
        unsettled,
    ) {
        (Some(choice), _, _) if choice.resolved => None,
        (_, Some(next), _) => Some(next),
        (_, None, Some(choice)) => match choice.pending.as_ref().or(choice.chosen.as_ref()) {
            None => None,
            Some(kept) => Some(
                serde_json::from_str::<LeadChoice>(kept)
                    .map_err(|error| ReadError::unreadable("a choice of lead", error))?,
            ),
        },
        _ => None,
    };
    let (pending_at, pending_time) = match &choice {
        None => (None, None),
        Some(choice) if choice.pending.is_none() => (choice.named, choice.named_at.clone()),
        Some(choice) => (Some(choice.sequence), Some(choice.at.clone())),
    };
    // An acknowledgement can belong to an earlier pick. An unresolved choice survives it, including after Stop removes the
    // live session; only that choice's resolved clear, or a new successfully started session, takes it out of the team.
    let unresolved = choice
        .as_ref()
        .is_none_or(|choice| !choice.resolved && (choice.pending.is_some() || !choice.explicit));
    let pending =
        pending.filter(|_| unresolved || pending_at.unwrap_or(0) >= actual.chosen.unwrap_or(0));
    let (session, session_at, session_time) = match pending {
        None => (
            actual.lead.clone(),
            actual.chosen,
            Some(actual.chosen_at.clone()),
        ),
        Some(pending) => {
            let own = Some(&actual.lead).filter(|own| own.agent_id == pending.agent_id);
            let lead = LeadChoice {
                model: pending.model.or_else(|| own?.model.clone()),
                effort: pending.effort.or_else(|| own?.effort.clone()),
                agent_id: pending.agent_id,
            };
            (lead, pending_at, pending_time)
        }
    };
    // New choices are ordered by the record, even on one clock tick. Older plans without that marker retain their saved
    // time.
    let newer_plan = match (plan_choice, session_at) {
        (Some(plan), Some(session)) => plan > session,
        _ => changed_at
            .is_some_and(|changed| changed > session_time.as_deref().unwrap_or(&actual.chosen_at)),
    };
    let next = if newer_plan {
        LeadChoice {
            agent_id: planned.agent_id,
            model: planned.model,
            effort: planned.effort,
        }
    } else {
        session
    };
    Ok(TeamLeads {
        untold: newer_plan && held_id == actual.id,
        current: Some(as_step(actual.lead)),
        next: as_step(next),
    })
}
