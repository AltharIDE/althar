//! How often each model ended a step twice without its report, once after it was reminded, in the last week
//! (packages/runtime/src/agents/models/missedReports.ts): a count per agent and model, the same model through two agents
//! apart, as the cause may be the way to it rather than the model. Read from the record, where Althar notes each such step.
//! The coordinator reads it beside each model, and the window beside each model in a plan's picker, so a model that keeps
//! doing it can be left out. Not a score.

use althar_agents::dates::iso;
use althar_rt_store::ReadError;
use althar_rt_store::reads::rows;
use rusqlite::Connection;

/// How far back the count reaches, in ms.
const SPAN: i64 = 7 * 24 * 60 * 60 * 1000;

/// An agent and model that missed a report, and how often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    /// The agent.
    pub agent_id: String,
    /// The model's id there; none where the agent's own default ran.
    pub model: Option<String>,
    /// How often.
    pub count: i64,
}

/// Each agent and model that missed a report in the last week, with how often.
pub fn missed_reports(connection: &Connection, now: i64) -> Result<Vec<Missed>, ReadError> {
    let since = iso(now - SPAN).unwrap_or_default();
    // The type as it is written, not given, so SQLite finds the facts by the index of them alone, not every fact.
    let read = rows(
        connection,
        "SELECT json_extract(payload, '$.agentId'), json_extract(payload, '$.model'), count(*)
         FROM record_events WHERE type = 'node_attempt.no_report' AND occurred_at >= ?1
         GROUP BY 1, 2 ORDER BY 3 DESC",
        [since],
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let missed = |(agent_id, model, count): (Option<String>, _, _)| {
        Some(Missed {
            agent_id: agent_id?,
            model,
            count,
        })
    };
    Ok(read.into_iter().filter_map(missed).collect())
}

/// How often one agent's model missed, of those read: 0 where it didn't.
pub fn missed_by(missed: &[Missed], agent_id: &str, model: Option<&str>) -> i64 {
    let of = |one: &&Missed| one.agent_id == agent_id && one.model.as_deref() == model;
    missed.iter().find(of).map_or(0, |one| one.count)
}

/// A count as a model's line says it: "ended 3 steps without a report this week".
pub fn missed_words(count: i64) -> String {
    let steps = if count == 1 {
        "a step".to_owned()
    } else {
        format!("{count} steps")
    };
    format!("ended {steps} without a report this week")
}
