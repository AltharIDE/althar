//! The person's preferences for the models agents offer, kept for the profile (docs/architecture/03;
//! packages/runtime/src/agents/models/preferences.ts): the agents they turned off as a whole and the models they switched
//! off, and a model's default effort, which a session on it starts at unless the plan or the person picks another.

use althar_domain::AggregateType;
use althar_record::{Change, WriteError, Writing, sql};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use rusqlite::Connection;

/// Writes what the person prefers of an agent and its models, and tells the windows of it.
pub fn prefer(
    writing: &Writing<'_>,
    agent_id: &str,
    write: impl FnOnce(&Writing<'_>) -> Result<(), WriteError>,
) -> Result<(), WriteError> {
    write(writing)?;
    writing.notify(&Change {
        project_id: None,
        aggregate_type: AggregateType::ModelPreference,
        aggregate_id: agent_id,
        revision: 1,
    })?;
    Ok(())
}

/// The models of an agent the person switched off (ADR-015), by the agent's ids for them.
pub fn blocked_models(connection: &Connection, agent_id: &str) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT model FROM model_blocks WHERE agent_id = ?1 ORDER BY model",
        [agent_id],
        |row| row.get(0),
    )
}

/// Switches one of an agent's models off, or on again.
pub fn set_model_blocked(
    writing: &Writing<'_>,
    agent_id: &str,
    model: &str,
    blocked: bool,
) -> Result<(), WriteError> {
    if blocked {
        let at = writing.timestamp()?;
        writing.run(
            sql!(
                "INSERT INTO model_blocks (agent_id, model, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (agent_id, model) DO NOTHING"
            ),
            [agent_id, model, &at],
        )?;
    } else {
        writing.run(
            sql!("DELETE FROM model_blocks WHERE agent_id = ?1 AND model = ?2"),
            [agent_id, model],
        )?;
    }
    Ok(())
}

/// The agents the person turned off as a whole: no plan, fallback, hand-on, review or aside goes to one, and no picker
/// offers its models. Its models switched off one by one stay as they were, for when it is turned on again.
pub fn agents_off(connection: &Connection) -> Result<Vec<String>, ReadError> {
    let off = "SELECT agent_id FROM agent_blocks ORDER BY agent_id";
    rows(connection, off, [], |row| row.get(0))
}

/// Whether the person turned the agent off as a whole (`agents_off`).
pub fn is_agent_off(connection: &Connection, agent_id: &str) -> Result<bool, ReadError> {
    let off = "SELECT 1 FROM agent_blocks WHERE agent_id = ?1";
    Ok(first(connection, off, [agent_id], |_| Ok(()))?.is_some())
}

/// Turns an agent off as a whole, or on again.
pub fn set_agent_off(writing: &Writing<'_>, agent_id: &str, off: bool) -> Result<(), WriteError> {
    if off {
        let at = writing.timestamp()?;
        writing.run(
            sql!(
                "INSERT INTO agent_blocks (agent_id, updated_at) VALUES (?1, ?2)
                 ON CONFLICT (agent_id) DO NOTHING"
            ),
            [agent_id, &at],
        )?;
    } else {
        writing.run(
            sql!("DELETE FROM agent_blocks WHERE agent_id = ?1"),
            [agent_id],
        )?;
    }
    Ok(())
}

/// The person's default effort for an agent's model; none where they set none.
pub fn default_effort(
    connection: &Connection,
    agent_id: &str,
    model: &str,
) -> Result<Option<String>, ReadError> {
    first(
        connection,
        "SELECT effort FROM model_preferences WHERE agent_id = ?1 AND model = ?2",
        [agent_id, model],
        |row| row.get(0),
    )
}

/// Every default effort the person set for an agent's models, each a model and its effort.
pub fn default_efforts(
    connection: &Connection,
    agent_id: &str,
) -> Result<Vec<(String, String)>, ReadError> {
    rows(
        connection,
        "SELECT model, effort FROM model_preferences WHERE agent_id = ?1 ORDER BY model",
        [agent_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

/// Takes the person's default effort for an agent's model away, so a session on it starts at the agent's own.
pub fn clear_default_effort(
    writing: &Writing<'_>,
    agent_id: &str,
    model: &str,
) -> Result<(), WriteError> {
    writing.run(
        sql!("DELETE FROM model_preferences WHERE agent_id = ?1 AND model = ?2"),
        [agent_id, model],
    )?;
    Ok(())
}

/// Sets it.
pub fn set_default_effort(
    writing: &Writing<'_>,
    agent_id: &str,
    model: &str,
    effort: &str,
) -> Result<(), WriteError> {
    let at = writing.timestamp()?;
    writing.run(
        sql!(
            "INSERT INTO model_preferences (agent_id, model, effort, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (agent_id, model) DO UPDATE SET effort = excluded.effort, updated_at = excluded.updated_at"
        ),
        [agent_id, model, effort, &at],
    )?;
    Ok(())
}
