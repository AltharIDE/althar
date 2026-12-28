//! What one project's own screens read of it: its pulse (packages/runtime/src/read/queries/projectSettings.ts), what the
//! person pinned in it (`pins`, home.ts), its notes (store/threads/notes.ts), its issue tracker
//! (connections/issues/projectTracker.ts) and the person's instructions (policy/instructions.ts).

use std::collections::BTreeMap;

use althar_kit::clock::iso_of_millis;
use althar_kit::js::date_parse;
use althar_kit::time::{Slot, Zone, instant_of, local_of};
use althar_rt_store::ReadError;
use althar_rt_store::reads::{first, rows};
use althar_wire::generated::{
    Instructions, InstructionsScope, ProjectNote, ProjectNoteKeptBy, ProjectPulse, ProjectPulseDay,
    ProjectTracker, ProjectTrackerContainer, ProjectTrackerGone,
};
use rusqlite::Connection;

use crate::Reading;

/// How many days back a project's pulse reads, from the start of the day that many days ago: 26 weeks, and today.
const PULSE_DAYS: i64 = 26 * 7;

/// Refuses a project that isn't there; one archived is.
fn there(connection: &Connection, project_id: &str) -> Result<(), ReadError> {
    let sql = "SELECT id FROM projects WHERE id = ?1";
    first(connection, sql, [project_id], |_| Ok(()))?
        .ok_or_else(|| ReadError::not_found("project", project_id))
}

/// When the project was made, and how many of its tasks merged each day since the start of the day `PULSE_DAYS` ago. Days
/// are counted here, not in SQL: the workspace's day is the runtime's own time zone, which SQLite's `localtime` may not
/// read the same.
pub fn pulse(
    connection: &Connection,
    reading: &Reading,
    project_id: &str,
) -> Result<ProjectPulse, ReadError> {
    let sql = "SELECT created_at FROM projects WHERE id = ?1";
    let since: String = first(connection, sql, [project_id], |row| row.get(0))?
        .ok_or_else(|| ReadError::not_found("project", project_id))?;
    let zone = Zone::local();
    let from = iso_of_millis(pulse_from(reading.clock.now_millis(), &zone));
    let merged: Vec<String> = rows(
        connection,
        "SELECT k.settled_at FROM tasks k
        WHERE k.project_id = ?1 AND k.state = 'done' AND k.settled_at >= ?2
          AND EXISTS (SELECT 1 FROM external_links l WHERE l.task_id = k.id AND l.kind = 'change' AND l.state = 'merged')",
        (project_id, from),
        |row| row.get(0),
    )?;
    let mut days = BTreeMap::new();
    for at in merged.iter().filter_map(|at| date_parse(at)) {
        *days
            .entry(local_of(at, &zone).date().to_string())
            .or_insert(0) += 1;
    }
    let day = |(day, merged)| ProjectPulseDay {
        day,
        merged,
        extra: Default::default(),
    };
    Ok(ProjectPulse {
        since,
        days: days.into_iter().map(day).collect(),
        extra: Default::default(),
    })
}

/// The start of the local day `PULSE_DAYS` before `now`'s. JavaScript sets the hours, then the date: the same midnight,
/// but an hour later on a day whose own midnight its zone skips.
fn pulse_from(now: i64, zone: &Zone) -> i64 {
    let today = local_of(now, zone).date();
    let day = (0..PULSE_DAYS).fold(today, |day, _| day.yesterday().unwrap_or(day));
    Slot::new(day.year(), day.month(), day.day(), 0, 0).map_or(now, |slot| instant_of(slot, zone))
}

/// The tasks a person pinned in a project, latest first: theirs alone.
pub fn pins(
    connection: &Connection,
    actor_id: &str,
    project_id: &str,
) -> Result<Vec<String>, ReadError> {
    rows(
        connection,
        "SELECT task_id FROM pins WHERE actor_id = ?1 AND project_id = ?2 ORDER BY pinned_at DESC, rowid DESC",
        (actor_id, project_id),
        |row| row.get(0),
    )
}

/// What the project keeps in mind, oldest first (`notesOf`).
pub fn notes(connection: &Connection, project_id: &str) -> Result<Vec<ProjectNote>, ReadError> {
    there(connection, project_id)?;
    rows(
        connection,
        "SELECT n.id, n.body, n.created_at, a.kind FROM project_notes n JOIN actors a ON a.id = n.created_by_actor_id
      WHERE n.project_id = ?1 AND n.dropped_at IS NULL ORDER BY n.created_at, n.rowid",
        [project_id],
        |row| {
            let kind: String = row.get(3)?;
            Ok(ProjectNote {
                id: row.get(0)?,
                body: row.get(1)?,
                created_at: row.get(2)?,
                kept_by: match kind.as_str() {
                    "person" => ProjectNoteKeptBy::Person,
                    _ => ProjectNoteKeptBy::Coordinator,
                },
                extra: Default::default(),
            })
        },
    )
}

/// The tracker a project's issues come from, by the connection it has now: the one it was bound with, or, that one taken
/// out, another to the same workspace. None where it has none; `gone` where no connection reaches it any more.
pub fn tracker(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<ProjectTracker>, ReadError> {
    there(connection, project_id)?;
    let bound = first(
        connection,
        "SELECT tracker_connection_id AS connection_id, tracker_container_id AS container_id, tracker_container_name AS container_name
       FROM projects WHERE id = ?1",
        [project_id],
        |row| Ok((row.get::<_, Option<String>>(0)?, row.get::<_, Option<String>>(1)?, row.get::<_, Option<String>>(2)?)),
    )?;
    let Some((Some(bound), container_id, container_name)) = bound else {
        return Ok(None);
    };
    let container = container_id.map(|id| ProjectTrackerContainer {
        name: container_name.unwrap_or_else(|| id.clone()),
        id,
        extra: Default::default(),
    });
    let said = |connection_id, gone| ProjectTracker {
        connection_id,
        container,
        gone: Some(gone),
        extra: Default::default(),
    };
    let sql = include_str!("sql/projectTracker.sql");
    if let Some(now) = first(connection, sql, [&bound], |row| row.get(0))? {
        return Ok(Some(said(now, None)));
    }
    let was = first(
        connection,
        "SELECT product, web_url, workspace_name FROM connections WHERE id = ?1",
        [&bound],
        |row| {
            Ok(ProjectTrackerGone {
                product: row.get(0)?,
                web_url: row.get(1)?,
                workspace: row.get(2)?,
                extra: Default::default(),
            })
        },
    )?;
    Ok(was.map(|was| said(bound, Some(was))))
}

/// The person's instructions for every project, and, where one is named, that project's after them: each with its words,
/// empty where there are none.
pub fn instructions(
    connection: &Connection,
    project_id: Option<&str>,
) -> Result<Vec<Instructions>, ReadError> {
    let mut sets = vec![("everywhere", InstructionsScope::Everywhere, "")];
    if let Some(project_id) = project_id {
        there(connection, project_id)?;
        sets.push(("project", InstructionsScope::Project, project_id));
    }
    let read = |(named, scope, id)| {
        let sql = "SELECT body, changed_at FROM instructions WHERE scope = ?1 AND scope_id = ?2";
        let kept = first(connection, sql, [named, id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
        let (body, changed_at) = kept.map_or((String::new(), None), |(body, at)| (body, Some(at)));
        Ok(Instructions {
            scope,
            body,
            changed_at,
            extra: Default::default(),
        })
    };
    sets.into_iter().map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pulse_begins_with_a_local_day() {
        let at = |text: &str| date_parse(text).unwrap();
        // 1 October is 182 days before 1 April 2027, and an hour ahead of it: the clocks go back in between, and on again.
        let zone = Zone::named("Europe/Budapest");
        let from = pulse_from(at("2027-04-01T10:00:00.000Z"), &zone);
        assert_eq!(iso_of_millis(from), "2026-09-30T22:00:00.000Z");
        let from = pulse_from(at("2027-02-01T23:30:00.000Z"), &zone);
        assert_eq!(iso_of_millis(from), "2026-08-03T22:00:00.000Z");
    }
}
