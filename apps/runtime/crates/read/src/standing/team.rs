//! Who leads a task, as its card says it: who last did, and who does from the next turn.

use althar_rt_sessions::team_lead::{HeldLead, team_leads_of};
use althar_rt_store::ReadError;
use althar_rt_store::plan_parameters::{PlanStep, StepKey};
use rusqlite::Connection;
use serde_json::{Value, json};

use super::line::minding::Session;
use crate::json::{is_true, text, text_or_none};

pub struct Leads {
    /// The last lead that started, as a step of the plan; none before one did.
    pub current: Option<Value>,
    pub next: Value,
}

fn shown(step: &PlanStep) -> Value {
    let mut shown = json!({ "key": "implement", "agentId": step.agent_id, "model": step.model });
    if let Some(effort) = &step.effort {
        shown["effort"] = effort.as_str().into();
    }
    shown["skipped"] = step.skipped.into();
    shown
}

/// `planned` is the plan's own lead, `changed_at` when the plan last named one, and `on` the session on its thread, whose own
/// choice comes before its record's.
pub fn leads(
    connection: &Connection,
    thread_id: &str,
    planned: &Value,
    changed_at: Option<&str>,
    on: Option<&Session>,
) -> Result<Leads, ReadError> {
    let own = |key: &str| text_or_none(planned, key).map(str::to_owned);
    let step = PlanStep {
        key: StepKey::Implement,
        agent_id: text(planned, "agentId").to_owned(),
        model: own("model"),
        effort: own("effort"),
        skipped: is_true(planned, "skipped"),
    };
    let held = on.map(|on| HeldLead {
        session_id: on.session_id.clone(),
        next_lead: on.next_lead.clone(),
    });
    let team = team_leads_of(connection, thread_id, step, changed_at, held.as_ref())?;
    Ok(match team.current {
        Some(current) => Leads {
            current: Some(shown(&current)),
            next: shown(&team.next),
        },
        None => Leads {
            current: None,
            next: planned.clone(),
        },
    })
}
