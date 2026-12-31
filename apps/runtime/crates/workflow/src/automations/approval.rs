//! Which of an automation's definitions the person said yes to, as the record keeps what became of it (packages/runtime/src/
//! workflow/tasks/automationApproval.ts).

use althar_record::json::Json;
use althar_record::rusqlite::Connection;
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};

use super::Definition;

/// The definitions the person said yes to, by number, the latest last: one they made themselves, wrote while it was on or
/// paused, or turned on; and what the coordinator made of one of those where it reached no further, so it didn't wait for
/// them. One the coordinator proposed or widened is none until they turn it on. An earlier Althar had the coordinator turn one
/// on as the person said to, and that was their yes to it as it stood: its record says no definition, which every one since
/// does.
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
                let on = said.get("on") == Some(&Json::Bool(true));
                waits = !on;
                theirs || on
            }
            "automation.turned_on" => {
                waits = false;
                theirs || said.get("definition").is_none()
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

/// One of its definitions, by number; none where it can't be read.
fn definition_at(
    connection: &Connection,
    automation_id: &str,
    number: i64,
) -> Result<Option<Definition>, ReadError> {
    let sql = "SELECT name, prompt, parts FROM automation_definitions WHERE automation_id = ?1 AND number = ?2";
    let kept: Option<(String, String, String)> =
        first(connection, sql, (automation_id, number), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?;
    Ok(kept.and_then(|(name, prompt, parts)| Definition::stored(&name, &prompt, &parts)))
}

/// Whether a definition, whichever of the automation's it was, is one the person said yes to.
pub(super) fn said_yes_to(
    connection: &Connection,
    automation_id: &str,
    definition: &Definition,
) -> Result<bool, ReadError> {
    for number in approved_of(connection, automation_id)? {
        if definition_at(connection, automation_id, number)?.as_ref() == Some(definition) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether an automation was paused, by the person or by itself, since the change that made one of its definitions.
pub(super) fn paused_since(
    connection: &Connection,
    automation_id: &str,
    number: i64,
) -> Result<bool, ReadError> {
    let sql = "SELECT type, payload FROM record_events
        WHERE aggregate_type = 'automation' AND aggregate_id = ?1
          AND type IN ('automation.changed', 'automation.paused', 'automation.paused_itself')
        ORDER BY sequence";
    let events: Vec<(String, String)> = rows(connection, sql, [automation_id], |row| {
        Ok((row.get(0)?, row.get(1)?))
    })?;
    let made = |(kind, payload): &(String, String)| {
        let said = Json::parse(payload).unwrap_or(Json::Null);
        kind == "automation.changed" && said.get("definition") == Some(&Json::from(number))
    };
    let made = events.iter().rposition(made).map_or(0, |at| at + 1);
    let mut since = events.iter().skip(made);
    Ok(since.any(|(kind, _)| kind != "automation.changed"))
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
    definition_at(connection, automation_id, number)
}
