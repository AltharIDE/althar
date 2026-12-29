//! A lead Althar handed to another agent stands in for it (packages/runtime/src/sessions/standIn.ts): because its own ran
//! out of usage, was nearly out as a step began, or ended a step twice without its report. The task's lead stays the one
//! it was given, and takes the thread back once it is back (`when_back`), from the next turn, and after a stop or a
//! restart. It is kept with the session that stands in, in its `provider_session.starting` fact, so it holds across a
//! restart, and a fresh session of the stand-in carries it on. It lasts until the given lead has actually started again:
//! one queued back that can't start leaves it, so a later turn or restart tries again. A choice of lead made on that
//! session since ends it: who leads is theirs from then on.

use althar_kit::js::date_parse;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::first;
use serde::{Deserialize, Deserializer, Serialize};

use crate::lead_choice::LeadChoice;

/// Why one stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandsInWhy {
    /// Its usage ran out.
    Limit,
    /// It was nearly out as a step began.
    Low,
    /// It ended a step twice without its report.
    Stall,
}

/// A field that may be left out, but isn't null where it is there.
fn said<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// Who a stand-in stands in for, and until when that one is out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StandIn {
    pub agent_id: String,
    #[serde(deserialize_with = "Option::deserialize")]
    pub model: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub effort: Option<String>,
    /// The account it ran out on, whose reset brings it back; none where the agent has none of its own.
    #[serde(deserialize_with = "Option::deserialize")]
    pub account_id: Option<String>,
    /// When it is tried again, as the limit said, or its window resets; none where it stands in for a step.
    #[serde(deserialize_with = "Option::deserialize")]
    pub until: Option<String>,
    /// Why it stands in: its usage ran out where none is said, as before this was kept.
    #[serde(default, deserialize_with = "said")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<StandsInWhy>,
    /// The step attempt it took over, for a stall: once that has ended, the given lead leads again.
    #[serde(default, deserialize_with = "said")]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_id: Option<String>,
}

impl StandIn {
    /// The lead it stands in for.
    fn lead(&self) -> LeadChoice {
        LeadChoice {
            agent_id: self.agent_id.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
        }
    }

    /// Who it stands in for, read against the task's lead as it is now: none where it is on the task's own model, as it
    /// then is the lead, through another agent; and the task's lead where it stood in for another model (one the task no
    /// longer has, or a stand-in before it), so the thread goes back to the lead the task has. That lead is back once its
    /// agent has usage: what kept the other model away (its reset, the step it failed) isn't its.
    pub fn for_task(
        self,
        on: &LeadChoice,
        lead: Option<&LeadChoice>,
        same: impl Fn(&LeadChoice, &LeadChoice) -> bool,
    ) -> Option<Self> {
        let Some(lead) = lead.filter(|lead| lead.model.is_some()) else {
            return Some(self);
        };
        if on.model.is_some() && same(on, lead) {
            return None;
        }
        if self.model.is_some() && same(&self.lead(), lead) {
            return Some(self);
        }
        Some(Self {
            agent_id: lead.agent_id.clone(),
            model: lead.model.clone(),
            effort: lead.effort.clone(),
            account_id: None,
            until: None,
            why: Some(StandsInWhy::Limit),
            attempt_id: None,
        })
    }
}

/// Who leads a session's task as last chosen: the plan's lead, or a pick of lead made on its thread since, whichever came
/// last.
fn task_lead_of(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<LeadChoice>, ReadError> {
    let plan: Option<(Option<LeadChoice>, Option<i64>)> = first(
        connection,
        "SELECT json_extract(s.value, '$.agentId') AS agent_id, json_extract(s.value, '$.model') AS model,
        json_extract(s.value, '$.effort') AS effort,
        (SELECT max(f.sequence) FROM record_events f WHERE f.aggregate_type = 'task_plan' AND f.aggregate_id = p.id
          AND (f.type = 'task_plan.proposed' OR (f.type = 'task_plan.changed' AND json_extract(f.payload, '$.leadChanged') IS NOT NULL)))
          AS sequence
      FROM provider_sessions ps JOIN threads t ON t.id = ps.thread_id AND t.kind = 'task'
      JOIN task_plans p ON p.task_id = t.task_id AND p.state IN ('proposed', 'accepted'), json_each(p.parameters, '$.steps') s
      WHERE ps.id = ?1 AND json_extract(s.value, '$.key') = 'implement'
      ORDER BY p.proposed_at DESC LIMIT 1",
        [session_id],
        |row| {
            let (model, effort) = (row.get(1)?, row.get(2)?);
            let lead = row.get::<_, Option<String>>(0)?.map(|agent_id| LeadChoice {
                agent_id,
                model,
                effort,
            });
            Ok((lead, row.get(3)?))
        },
    )?;
    let (planned, planned_at) = plan.unwrap_or_default();
    let pick: Option<(String, i64)> = first(
        connection,
        "SELECT json_extract(f.payload, '$.choice') AS choice, f.sequence FROM record_events f
      JOIN provider_sessions s ON s.id = f.aggregate_id
      WHERE s.thread_id = (SELECT thread_id FROM provider_sessions WHERE id = ?1)
        AND f.aggregate_type = 'provider_session' AND f.type = 'provider_session.lead_choice_changed'
        AND json_extract(f.payload, '$.choice') IS NOT NULL
      ORDER BY f.sequence DESC LIMIT 1",
        [session_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    match pick {
        Some((picked, at)) if planned.is_none() || at > planned_at.unwrap_or(0) => {
            let picked = serde_json::from_str(&picked)
                .map_err(|error| ReadError::unreadable("a choice of lead", error))?;
            Ok(Some(picked))
        }
        _ => Ok(planned),
    }
}

/// Who a session was started standing in for, while that holds: as kept, before it is read against the task's lead. None
/// where it was started as chosen, or chosen for since.
fn kept_stand_in_of(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<StandIn>, ReadError> {
    let kept: Option<Option<String>> = first(
        connection,
        "SELECT json_extract(f.payload, '$.standsIn') AS stands_in FROM record_events f
      WHERE f.aggregate_type = 'provider_session' AND f.aggregate_id = ?1 AND f.type = 'provider_session.starting'
        AND NOT EXISTS (SELECT 1 FROM record_events later
          WHERE later.aggregate_type = 'provider_session' AND later.aggregate_id = f.aggregate_id AND later.sequence > f.sequence
            AND (later.type IN ('provider_session.model_changed', 'provider_session.effort_changed')
              OR (later.type = 'provider_session.lead_choice_changed' AND json_extract(later.payload, '$.choice') IS NOT NULL)))
      LIMIT 1",
        [session_id],
        |row| row.get(0),
    )?;
    // One a newer Althar kept in another shape stands in for no one here.
    Ok(kept
        .flatten()
        .and_then(|kept| serde_json::from_str(&kept).ok()))
}

/// Who a session stands in for as kept, with what it is read against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    stands_in: StandIn,
    /// What the session runs, and the task's lead now; none where there is no model to read against.
    against: Option<(LeadChoice, LeadChoice)>,
}

impl Standing {
    /// Whether the agents' models are needed to read it: only where there is a lead to read it against.
    pub fn needs_models(&self) -> bool {
        self.against.is_some()
    }

    /// Who the session stands in for, while it still does; none where it is on the task's own model. `same` says whether
    /// two choices run the same model, whichever agents offer it.
    pub fn read(self, same: impl Fn(&LeadChoice, &LeadChoice) -> bool) -> Option<StandIn> {
        match self.against {
            None => Some(self.stands_in),
            Some((on, lead)) => self.stands_in.for_task(&on, Some(&lead), same),
        }
    }
}

/// Who the session stands in for, before the agents' models are read; none where it was started as chosen, or chosen for
/// since.
pub fn stand_in_of(
    connection: &Connection,
    session_id: &str,
) -> Result<Option<Standing>, ReadError> {
    let Some(stands_in) = kept_stand_in_of(connection, session_id)? else {
        return Ok(None);
    };
    let session = first(
        connection,
        "SELECT agent_id, model FROM provider_sessions WHERE id = ?1",
        [session_id],
        |row| {
            Ok(LeadChoice {
                agent_id: row.get(0)?,
                model: row.get(1)?,
                effort: None,
            })
        },
    )?;
    let lead = task_lead_of(connection, session_id)?.filter(|lead| lead.model.is_some());
    Ok(Some(Standing {
        stands_in,
        against: session.zip(lead),
    }))
}

/// When the lead a session stands in for is back, in milliseconds (0: now): once its account isn't out, and, nearly out as
/// a step began, its window has reset; once the step it failed is over. None while that step is still under way. `out`
/// says until when its account is out of usage, where it is; it is asked only where that matters.
pub fn when_back(
    connection: &Connection,
    stands_in: &StandIn,
    out: impl FnOnce(&StandIn) -> Result<Option<String>, ReadError>,
) -> Result<Option<i64>, ReadError> {
    if stands_in.why == Some(StandsInWhy::Stall) {
        let Some(attempt_id) = &stands_in.attempt_id else {
            return Ok(Some(0));
        };
        let state: Option<String> = first(
            connection,
            "SELECT state FROM node_attempts WHERE id = ?1",
            [attempt_id],
            |row| row.get(0),
        )?;
        let under_way = matches!(
            state.as_deref(),
            Some("admitted" | "running" | "waiting_attention" | "held")
        );
        return Ok((!under_way).then_some(0));
    }
    // A time that doesn't read is never reached, as in JavaScript.
    let at = |until: Option<&String>| match until {
        None => Some(0),
        Some(until) => date_parse(until),
    };
    let spent = at(out(stands_in)?.as_ref());
    let low = stands_in.why == Some(StandsInWhy::Low);
    let reset = at(stands_in.until.as_ref().filter(|_| low));
    Ok(spent.zip(reset).map(|(spent, reset)| spent.max(reset)))
}

/// Whether the lead a session stands in for is back at `now`.
pub fn is_back(
    connection: &Connection,
    stands_in: &StandIn,
    now: i64,
    out: impl FnOnce(&StandIn) -> Result<Option<String>, ReadError>,
) -> Result<bool, ReadError> {
    Ok(when_back(connection, stands_in, out)?.is_some_and(|at| at <= now))
}
