//! Which of an automation's definitions the person said yes to, as the record keeps what became of it (packages/runtime/src/
//! workflow/tasks/automationApproval.ts).

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::Definition;

/// The definitions the person said yes to, by number, the latest last: one they made themselves, wrote while it was on or
/// paused, or turned on; and what the coordinator made of one of those where it reached no further, so it didn't wait for
/// them. One the coordinator proposed or widened is none until they turn it on, and turned on for the coordinator, as an
/// earlier Althar did, is none by that.
pub(super) fn approved_of(
    connection: &Connection,
    automation_id: &str,
) -> Result<Vec<i64>, ReadError> {
    let sql = "SELECT e.type, a.kind = 'person', e.payload FROM record_events e JOIN actors a ON a.id = e.actor_id
        WHERE e.aggregate_type = 'automation' AND e.aggregate_id = ?1
          AND e.type IN ('automation.made', 'automation.changed', 'automation.turned_on')
        ORDER BY e.sequence";
    let events: Vec<(String, bool, String)> = rows(connection, sql, [automation_id], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    })?;
    let mut approved: Vec<i64> = Vec::new();
    let mut number = 1;
    // Whether it waits for the person to turn it on.
    let mut waits = false;
    for (kind, theirs, payload) in events {
        let said = Json::parse(&payload).unwrap_or(Json::Null);
        let state = said.text_of("state");
        let had = approved.last() == Some(&number);
        let yes = match kind.as_str() {
            "automation.made" => {
                waits = said.get("on") != Some(&Json::Bool(true));
                theirs
            }
            "automation.turned_on" => {
                waits = false;
                theirs
            }
            _ => {
                number = match said.get("definition") {
                    Some(Json::Number(definition)) => *definition as i64,
                    _ => number + 1,
                };
                waits = state.map_or(waits, |state| state == "proposed");
                state != Some("proposed") && if theirs { had || !waits } else { had && !waits }
            }
        };
        if yes && approved.last() != Some(&number) {
            approved.push(number);
        }
    }
    Ok(approved)
}

/// Whether the person said yes to the definition an automation has now, its `revision`.
pub fn is_approved(
    connection: &Connection,
    automation_id: &str,
    revision: i64,
) -> Result<bool, ReadError> {
    Ok(approved_of(connection, automation_id)?.last() == Some(&revision))
}

/// What the person last said yes to, where that isn't the definition it has now, its `revision`.
pub(super) fn approved_before(
    connection: &Connection,
    automation_id: &str,
    revision: i64,
) -> Result<Option<Definition>, ReadError> {
    let latest = approved_of(connection, automation_id)?.last().copied();
    let Some(number) = latest.filter(|number| *number != revision) else {
        return Ok(None);
    };
    let sql = "SELECT name, prompt, parts FROM automation_definitions WHERE automation_id = ?1 AND number = ?2";
    let kept: Option<(String, String, String)> =
        first(connection, sql, (automation_id, number), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(kept.and_then(|(name, prompt, parts)| Definition::stored(&name, &prompt, &parts)))
}
