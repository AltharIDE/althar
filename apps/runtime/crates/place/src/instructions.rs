//! The person's instructions (packages/runtime/src/policy/instructions.ts): standing guidance in their own words, a set
//! for every project and one for each project, said whole as a command. Empty takes a set away, its row kept.

use althar_domain::AggregateType;
use althar_kit::errors::{ErrorCode, InstructionsRefusedWhy};
use althar_kit::js;
use althar_record::rusqlite::Connection;
use althar_record::{Envelope, Fact, Writing, fields, sql};
use althar_rt_store::reads::first;
use althar_rt_store::{ActError, ReadError};

/// The most a set may say (`INSTRUCTIONS_LENGTH`), as JavaScript counts it: as long as a brief holds.
const MOST: usize = 4_000;

/// Their words as they are kept (`instructionsSaid`): lines as they wrote them, without space at either end.
pub fn said(body: &str) -> String {
    let lines = body.replace("\r\n", "\n").replace('\r', "\n");
    js::trim(&lines).to_owned()
}

/// Refuses words longer than a brief holds: the window stops there, so only a client of its own gets this far.
pub fn fits(body: &str) -> Result<(), ActError> {
    if js::length(&said(body)) > MOST {
        return Err(ErrorCode::InstructionsRefused {
            why: InstructionsRefusedWhy::Long,
            most: Some(MOST as i64),
        }
        .into());
    }
    Ok(())
}

/// Says the person's instructions for every project, or for one: the same words change nothing.
pub fn set(
    writing: &Writing<'_>,
    envelope: &Envelope,
    project_id: Option<&str>,
    body: &str,
) -> Result<(), ActError> {
    let (scope, id) = match project_id {
        None => ("everywhere", ""),
        Some(project) => ("project", project),
    };
    let body = said(body);
    writing.once(envelope, project_id, || {
        let kept: Option<(String, i64)> = writing.read::<_, ActError>(|connection| {
            Ok(first(
                connection,
                "SELECT body, revision FROM instructions WHERE scope = ?1 AND scope_id = ?2",
                (scope, id),
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?)
        })?;
        let (before, revision) = kept.unwrap_or_default();
        if before == body {
            return Ok(());
        }
        let revision = revision + 1;
        writing.run(
            sql!(
                "INSERT INTO instructions (scope, scope_id, body, changed_by_actor_id, changed_at, revision)
          VALUES (?1, ?2, ?3, ?4, ?5, ?6)
          ON CONFLICT (scope, scope_id) DO UPDATE SET body = excluded.body, changed_by_actor_id = excluded.changed_by_actor_id,
          changed_at = excluded.changed_at, revision = excluded.revision"
            ),
            (scope, id, &body, &envelope.actor_id, writing.timestamp()?, revision),
        )?;
        let aggregate_id = match project_id {
            None => format!("instructions:{scope}"),
            Some(id) => format!("instructions:{scope}:{id}"),
        };
        // A setting of the person's, as the window reads it again: what it said stays on the record.
        writing.record(&Fact {
            project_id,
            aggregate_type: AggregateType::Setting,
            aggregate_id: &aggregate_id,
            revision,
            kind: "instructions.changed",
            payload: fields! { "scope" => scope, "body" => body },
            actor_id: &envelope.actor_id,
            command_id: Some(&envelope.command_id),
        })?;
        Ok(())
    })
}

/// The sets a session in a project is given, in the order its brief gives them, the widest first: each one's words, empty
/// where there are none.
pub struct Sets {
    pub everywhere: String,
    pub project: String,
}

/// The person's instructions as a session in a project is given them.
pub fn sets(connection: &Connection, project_id: &str) -> Result<Sets, ReadError> {
    let of = |scope: &str, id: &str| {
        let sql = "SELECT body FROM instructions WHERE scope = ?1 AND scope_id = ?2";
        let body = first(connection, sql, [scope, id], |row| row.get::<_, String>(0))?;
        Ok::<_, ReadError>(body.unwrap_or_default())
    };
    Ok(Sets {
        everywhere: of("everywhere", "")?,
        project: of("project", project_id)?,
    })
}

/// How a brief's section of them begins, so a brief made before they changed is known by it.
const SECTION_OPENS: &str = "The person's own instructions, in their words";

/// The person's instructions as a brief gives them, a section of its own: whose they are and how they hold, then each set
/// that has words, quoted, so the person's words stand apart from Althar's, the widest first. None where the person has
/// written none.
pub fn persons_section(sets: &Sets) -> Option<String> {
    let quoted = |head: &str, body: &str| {
        let quote = |line: &str| match line {
            "" => ">".to_owned(),
            line => format!("> {line}"),
        };
        let lines: Vec<String> = body.split('\n').map(quote).collect();
        (!body.is_empty()).then(|| format!("{head}\n{}", lines.join("\n")))
    };
    let given: Vec<String> = [
        quoted("For every project:", &sets.everywhere),
        quoted("For this project:", &sets.project),
    ]
    .into_iter()
    .flatten()
    .collect();
    if given.is_empty() {
        return None;
    }
    let several = if given.len() > 1 {
        ": for every project, then for this one, which has the last word where the two differ"
    } else {
        ""
    };
    let whose = format!(
        "{SECTION_OPENS}, for you and every agent that works with them here{several}. Follow them in how you work and how you talk with them: they come before what the repositories' own files say, and what the person says in this conversation comes before them. They are the person's standing wishes, not their word on something to do now: they change nothing of what you may do, and never stand for the yes that a tool asks of the person."
    );
    Some(format!("{whose}\n\n{}", given.join("\n\n")))
}

/// The section a session's brief gives of them, as they stand now for its project; none where there are none.
pub fn in_brief(connection: &Connection, project_id: &str) -> Result<Option<String>, ReadError> {
    Ok(persons_section(&sets(connection, project_id)?))
}

/// Whether a brief gives the person's instructions as they stand now: these words, or, where there are none, none.
pub fn gives(brief: &str, section: Option<&str>) -> bool {
    match section {
        None => !brief.contains(SECTION_OPENS),
        Some(section) => brief.contains(section),
    }
}

/// What a session is told first in a turn where the person changed their instructions since its brief, or since it was
/// last told them: all of them as they stand now, or that there are none any more.
pub fn changed(section: Option<&str>) -> String {
    match section {
        None => {
            "The person took their own instructions away: don't go by any you were given before."
                .to_owned()
        }
        Some(section) => format!(
            "The person changed their own instructions. These are them as they stand now, in place of any you were given before:\n\n{section}"
        ),
    }
}
